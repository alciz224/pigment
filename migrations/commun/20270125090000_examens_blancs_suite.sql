-- Examens blancs, suite (écran B45, D-105). Un lancement par erreur se défait tant qu'aucune
-- note n'est saisie : la session revient en préparation et ses feuilles se retirent. Et comme une
-- session en préparation se modifie maintenant, ses épreuves se vérifient au lancement.

CREATE OR REPLACE FUNCTION session_examen_blanc_controler() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode = force_custom_plan AS $$
DECLARE
    p record;
BEGIN
    IF NEW.serie_id IS NULL
       AND EXISTS (SELECT 1 FROM niveau_serie WHERE niveau_id = NEW.niveau_id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'SERIE_REQUISE' USING ERRCODE = 'P0001';
    END IF;
    SELECT cp.date_debut, cp.date_fin, k.annee_scolaire_id, k.cycle_id INTO p
      FROM calendrier_periode cp JOIN calendrier k ON k.id = cp.calendrier_id
     WHERE cp.id = NEW.calendrier_periode_id;
    IF p.annee_scolaire_id <> NEW.annee_scolaire_id
       OR p.cycle_id <> (SELECT cycle_id FROM niveau WHERE id = NEW.niveau_id) THEN
        RAISE EXCEPTION 'SESSION_AUTRE_CYCLE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date_debut < p.date_debut OR NEW.date_fin > p.date_fin THEN
        RAISE EXCEPTION 'SESSION_HORS_PERIODE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF OLD.statut <> 'preparation'
           AND (NEW.niveau_id, NEW.serie_id, NEW.calendrier_periode_id, NEW.date_debut,
                NEW.date_fin, NEW.compte_dans_moyennes, NEW.deleted_at)
               IS DISTINCT FROM
               (OLD.niveau_id, OLD.serie_id, OLD.calendrier_periode_id, OLD.date_debut,
                OLD.date_fin, OLD.compte_dans_moyennes, OLD.deleted_at) THEN
            RAISE EXCEPTION 'SESSION_LANCEE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.statut <> OLD.statut
           AND (OLD.statut, NEW.statut) NOT IN (('preparation', 'en_cours'),
                                                ('en_cours', 'preparation'),
                                                ('en_cours', 'publiee'),
                                                ('publiee', 'en_cours')) THEN
            RAISE EXCEPTION 'SESSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
        END IF;
        -- Défaire le lancement : jamais par-dessus une note.
        IF OLD.statut = 'en_cours' AND NEW.statut = 'preparation' AND EXISTS (
            SELECT 1 FROM note n
              JOIN evaluation v ON v.id = n.evaluation_id AND v.deleted_at IS NULL
              JOIN epreuve_examen_blanc e ON e.id = v.epreuve_examen_blanc_id
             WHERE e.session_id = NEW.id AND n.deleted_at IS NULL AND n.statut <> 'non_saisie') THEN
            RAISE EXCEPTION 'SESSION_NOTEE' USING ERRCODE = 'P0001';
        END IF;
        -- Lancer : les dates ou le niveau ont pu changer depuis que l'épreuve est posée.
        IF OLD.statut = 'preparation' AND NEW.statut = 'en_cours' THEN
            IF EXISTS (SELECT 1 FROM epreuve_examen_blanc e
                        WHERE e.session_id = NEW.id AND e.deleted_at IS NULL
                          AND e.date NOT BETWEEN NEW.date_debut AND NEW.date_fin) THEN
                RAISE EXCEPTION 'EPREUVE_HORS_SESSION' USING ERRCODE = 'P0001';
            END IF;
            IF EXISTS (SELECT 1 FROM epreuve_examen_blanc e
                        WHERE e.session_id = NEW.id AND e.deleted_at IS NULL
                          AND NOT EXISTS (
                              SELECT 1 FROM programme g
                               WHERE g.annee_scolaire_id = NEW.annee_scolaire_id
                                 AND g.niveau_id = NEW.niveau_id AND g.matiere_id = e.matiere_id
                                 AND g.deleted_at IS NULL
                                 AND (g.serie_id IS NULL OR g.serie_id IS NOT DISTINCT FROM NEW.serie_id))) THEN
                RAISE EXCEPTION 'EPREUVE_HORS_PROGRAMME' USING ERRCODE = 'P0001';
            END IF;
        END IF;
    ELSIF NEW.statut <> 'preparation' THEN
        RAISE EXCEPTION 'SESSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- L'évaluation d'une épreuve suit sa session : elle se retire seulement quand la session est
-- revenue en préparation, et rien d'autre ne change en elle.
CREATE OR REPLACE FUNCTION evaluation_garder_examen_blanc() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode = force_custom_plan AS $$
BEGIN
    IF OLD.epreuve_examen_blanc_id IS NULL THEN
        RETURN NEW;
    END IF;
    IF (NEW.libelle, NEW.date, NEW.note_sur, NEW.compte_dans_moyenne, NEW.attribution_id,
        NEW.enseignant_id, NEW.epreuve_examen_blanc_id)
       IS DISTINCT FROM
       (OLD.libelle, OLD.date, OLD.note_sur, OLD.compte_dans_moyenne, OLD.attribution_id,
        OLD.enseignant_id, OLD.epreuve_examen_blanc_id)
       OR (NEW.deleted_at IS DISTINCT FROM OLD.deleted_at
           AND (NEW.deleted_at IS NULL OR NOT EXISTS (
               SELECT 1 FROM epreuve_examen_blanc e JOIN session_examen_blanc s ON s.id = e.session_id
                WHERE e.id = OLD.epreuve_examen_blanc_id AND s.statut = 'preparation'))) THEN
        RAISE EXCEPTION 'EVALUATION_D_EXAMEN_BLANC' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
