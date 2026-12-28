-- B31 (D-090) : corriger l'année et ses calendriers sans rien laisser dehors.

-- Deux années d'une école ne se chevauchent pas : une date dit toujours de quelle année elle est.
ALTER TABLE annee_scolaire ADD CONSTRAINT annee_scolaire_chevauchement EXCLUDE USING gist (
    ecole_id WITH =, daterange(date_debut, date_fin, '[]') WITH &&) WHERE (deleted_at IS NULL);

-- Déplacer plusieurs périodes d'un coup : le chevauchement se vérifie à la fin de
-- l'instruction, pas ligne par ligne.
ALTER TABLE calendrier_periode DROP CONSTRAINT calendrier_periode_chevauchement;
ALTER TABLE calendrier_periode ADD CONSTRAINT calendrier_periode_chevauchement EXCLUDE USING gist (
    calendrier_id WITH =, daterange(date_debut, date_fin, '[]') WITH &&)
    WHERE (deleted_at IS NULL) DEFERRABLE INITIALLY IMMEDIATE;

-- Une période corrigée ou retirée ne laisse dehors ni évaluation, ni session d'examen blanc,
-- ni note de conduite, ni bulletin. L'évaluation simultanée attend la ligne de la période.
CREATE FUNCTION calendrier_periode_garder_contenu() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL THEN
        IF EXISTS (SELECT 1 FROM evaluation WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL)
           OR EXISTS (SELECT 1 FROM session_examen_blanc
                       WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL)
           OR EXISTS (SELECT 1 FROM note_conduite
                       WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL)
           OR EXISTS (SELECT 1 FROM bulletin
                       WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'PERIODE_UTILISEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.date_debut > OLD.date_debut OR NEW.date_fin < OLD.date_fin THEN
        IF EXISTS (SELECT 1 FROM evaluation
                    WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL
                      AND date NOT BETWEEN NEW.date_debut AND NEW.date_fin)
           OR EXISTS (SELECT 1 FROM session_examen_blanc
                       WHERE calendrier_periode_id = NEW.id AND deleted_at IS NULL
                         AND (date_debut < NEW.date_debut OR date_fin > NEW.date_fin)) THEN
            RAISE EXCEPTION 'PERIODE_RETRECIE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    IF NEW.poids_moyenne_annuelle <> OLD.poids_moyenne_annuelle
       AND EXISTS (SELECT 1 FROM decision_fin_annee d
                     JOIN inscription i ON i.id = d.inscription_id
                     JOIN niveau n ON n.id = i.niveau_id
                     JOIN calendrier k ON k.id = NEW.calendrier_id
                    WHERE i.annee_scolaire_id = NEW.annee_scolaire_id AND n.cycle_id = k.cycle_id
                      AND d.deleted_at IS NULL AND i.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'POIDS_FIGES' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER calendrier_periode_contenu BEFORE UPDATE ON calendrier_periode
    FOR EACH ROW EXECUTE FUNCTION calendrier_periode_garder_contenu();

-- Le découpage peut changer tant que rien n'est noté : les anciennes périodes, retirées, gardent
-- leur type ; seules les périodes vivantes suivent celui du calendrier.
ALTER TABLE calendrier_periode DROP CONSTRAINT calendrier_periode_type_fk;
CREATE FUNCTION calendrier_periode_garder_type() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL
       AND NEW.type_periode_id <> (SELECT type_periode_id FROM calendrier
                                    WHERE id = NEW.calendrier_id FOR SHARE) THEN
        RAISE EXCEPTION 'PERIODE_AUTRE_DECOUPAGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER calendrier_periode_type BEFORE INSERT OR UPDATE ON calendrier_periode
    FOR EACH ROW EXECUTE FUNCTION calendrier_periode_garder_type();

CREATE FUNCTION calendrier_garder_reglages() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.type_periode_id <> OLD.type_periode_id
       AND EXISTS (SELECT 1 FROM calendrier_periode
                    WHERE calendrier_id = NEW.id AND deleted_at IS NULL
                      AND type_periode_id <> NEW.type_periode_id) THEN
        RAISE EXCEPTION 'PERIODE_AUTRE_DECOUPAGE' USING ERRCODE = 'P0001';
    END IF;
    -- D40 : la base se fige avec le premier bulletin ; une note de conduite s'y rapporte aussi.
    IF NEW.base_notation <> OLD.base_notation
       AND (EXISTS (SELECT 1 FROM bulletin WHERE calendrier_id = NEW.id AND deleted_at IS NULL)
            OR EXISTS (SELECT 1 FROM note_conduite c
                         JOIN calendrier_periode p ON p.id = c.calendrier_periode_id
                        WHERE p.calendrier_id = NEW.id AND c.deleted_at IS NULL)) THEN
        RAISE EXCEPTION 'BASE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER calendrier_reglages BEFORE UPDATE ON calendrier
    FOR EACH ROW EXECUTE FUNCTION calendrier_garder_reglages();

-- Changer les dates de l'année ne laisse dehors aucun jour déjà rempli. Les paiements n'en sont
-- pas : on paie avant la rentrée (D-089).
CREATE FUNCTION annee_scolaire_garder_jours() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.date_debut <= OLD.date_debut AND NEW.date_fin >= OLD.date_fin THEN
        RETURN NEW;
    END IF;
    IF EXISTS (SELECT 1 FROM jour_sans_cours WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                  AND (date_debut < NEW.date_debut OR date_fin > NEW.date_fin))
       OR EXISTS (SELECT 1 FROM appel WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND date NOT BETWEEN NEW.date_debut AND NEW.date_fin)
       OR EXISTS (SELECT 1 FROM absence WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND date NOT BETWEEN NEW.date_debut AND NEW.date_fin)
       OR EXISTS (SELECT 1 FROM absence_enseignant WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND date NOT BETWEEN NEW.date_debut AND NEW.date_fin)
       OR EXISTS (SELECT 1 FROM incident WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND date NOT BETWEEN NEW.date_debut AND NEW.date_fin)
       OR EXISTS (SELECT 1 FROM sanction WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND statut <> 'annulee'
                     AND (date_decision NOT BETWEEN NEW.date_debut AND NEW.date_fin
                          OR date_debut < NEW.date_debut OR date_fin > NEW.date_fin))
       OR EXISTS (SELECT 1 FROM modification_seance WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL
                     AND (date NOT BETWEEN NEW.date_debut AND NEW.date_fin
                          OR nouvelle_date NOT BETWEEN NEW.date_debut AND NEW.date_fin))
       OR EXISTS (SELECT 1 FROM version_emploi_du_temps WHERE annee_scolaire_id = NEW.id
                     AND deleted_at IS NULL
                     AND (date_debut < NEW.date_debut OR date_fin > NEW.date_fin)) THEN
        RAISE EXCEPTION 'ANNEE_RETRECIE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER annee_scolaire_jours BEFORE UPDATE ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_garder_jours();

-- Une année ouverte par erreur s'annule tant que l'école n'y a rien fait.
CREATE FUNCTION annee_scolaire_garder_contenu() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL OR OLD.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF OLD.statut <> 'preparation'
       OR EXISTS (SELECT 1 FROM classe WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM inscription WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM jour_sans_cours WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM paiement WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM arrete_caisse WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM grille_horaire WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM version_emploi_du_temps WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM message WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM admission_recue WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM transfert WHERE annee_scolaire_id = NEW.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'ANNEE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER annee_scolaire_contenu BEFORE UPDATE OF deleted_at ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_garder_contenu();

-- Rien ne naît dans une année dont l'ouverture est annulée, même si l'annulation passe pendant
-- que l'écriture attend le verrou de l'année.
CREATE FUNCTION outil_annee_presente() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL
       AND (SELECT deleted_at IS NOT NULL FROM annee_scolaire
             WHERE id = NEW.annee_scolaire_id FOR SHARE) THEN
        RAISE EXCEPTION 'ANNEE_ANNULEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['calendrier', 'calendrier_periode', 'ponderation', 'programme', 'tarif',
                             'classe', 'inscription', 'jour_sans_cours', 'paiement', 'arrete_caisse',
                             'grille_horaire', 'version_emploi_du_temps', 'message'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT ON %I
                          FOR EACH ROW EXECUTE FUNCTION outil_annee_presente()',
                       t || '_annee_presente', t);
    END LOOP;
END $$;
