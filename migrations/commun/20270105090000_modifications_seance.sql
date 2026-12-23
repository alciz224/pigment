-- Emploi du temps, deuxième partie (M9b ; section 14 de la référence, D105, D106 ; D-050) :
-- les changements d'une séance pour une date précise, sans toucher la version publiée, et
-- l'emploi du temps d'une date.

-- La demi-journée d'une heure : avant midi, le matin **[HYPOTHÈSE]**.
CREATE FUNCTION edt_demi(debut time) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE WHEN debut < '12:00' THEN 'matin' ELSE 'apres_midi' END
$$;

ALTER TABLE absence_enseignant ADD CONSTRAINT absence_enseignant_id_ecole_unique UNIQUE (id, ecole_id);

CREATE TABLE modification_seance (
    id                       uuid PRIMARY KEY,
    ecole_id                 uuid NOT NULL,
    annee_scolaire_id        uuid NOT NULL,
    seance_id                uuid NOT NULL,
    date                     date NOT NULL,
    type                     text NOT NULL CONSTRAINT modification_seance_type_valide
        CHECK (type IN ('annulation', 'remplacement', 'deplacement', 'changement_salle')),
    enseignant_remplacant_id uuid,
    -- Ce que fait le remplaçant s'il n'enseigne pas la matière (ex. étude surveillée).
    activite                 text CONSTRAINT modification_seance_activite_non_vide CHECK (btrim(activite) <> ''),
    nouvelle_date            date,
    nouveau_creneau_debut_id uuid,
    nouveau_creneau_fin_id   uuid,
    -- Recopiées des créneaux.
    nouvelle_heure_debut     time,
    nouvelle_heure_fin       time,
    salle_id                 uuid,
    absence_enseignant_id    uuid,
    motif                    text NOT NULL CONSTRAINT modification_seance_motif_non_vide CHECK (btrim(motif) <> ''),
    decidee_par              uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_remplacant_coherent CHECK (
        (type = 'remplacement') = (enseignant_remplacant_id IS NOT NULL)
        AND (activite IS NULL OR type = 'remplacement')),
    CONSTRAINT modification_seance_deplacement_coherent CHECK (
        (type = 'deplacement') = (nouvelle_date IS NOT NULL)
        AND (type = 'deplacement') = (nouveau_creneau_debut_id IS NOT NULL)
        AND (type = 'deplacement') = (nouveau_creneau_fin_id IS NOT NULL)),
    CONSTRAINT modification_seance_salle_coherente CHECK (
        (type <> 'changement_salle' OR salle_id IS NOT NULL)
        AND (salle_id IS NULL OR type IN ('changement_salle', 'deplacement'))),
    CONSTRAINT modification_seance_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_seance_fk FOREIGN KEY (seance_id, ecole_id)
        REFERENCES seance (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_remplacant_fk FOREIGN KEY (enseignant_remplacant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_creneau_debut_fk FOREIGN KEY (nouveau_creneau_debut_id, ecole_id)
        REFERENCES creneau (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_creneau_fin_fk FOREIGN KEY (nouveau_creneau_fin_id, ecole_id)
        REFERENCES creneau (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_salle_fk FOREIGN KEY (salle_id, ecole_id)
        REFERENCES salle (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT modification_seance_absence_fk FOREIGN KEY (absence_enseignant_id, ecole_id)
        REFERENCES absence_enseignant (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('modification_seance');
SELECT outil_proteger_annee('modification_seance');
CREATE UNIQUE INDEX modification_seance_unique ON modification_seance (seance_id, date)
    WHERE deleted_at IS NULL;
CREATE INDEX modification_seance_nouvelle_date ON modification_seance (annee_scolaire_id, nouvelle_date)
    WHERE deleted_at IS NULL AND type = 'deplacement';

-- Une modification : d'une séance d'une version publiée, un jour où la séance a lieu (dans
-- la validité de sa version, pas un jour sans cours) ; un remplaçant autre que l'enseignant ;
-- une absence de cet enseignant ce jour-là ; un déplacement vers des créneaux de la grille de
-- la classe, un jour de l'année où la classe a cours. Les heures sont recopiées.
CREATE FUNCTION modification_seance_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s seance%ROWTYPE;
    v version_emploi_du_temps%ROWTYPE;
    y annee_scolaire%ROWTYPE;
    d creneau%ROWTYPE;
    f creneau%ROWTYPE;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'UPDATE' AND (NEW.seance_id, NEW.date) IS DISTINCT FROM (OLD.seance_id, OLD.date) THEN
        RAISE EXCEPTION 'MODIFICATION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO s FROM seance WHERE id = NEW.seance_id;
    SELECT * INTO v FROM version_emploi_du_temps WHERE id = s.version_id;
    SELECT * INTO y FROM annee_scolaire WHERE id = v.annee_scolaire_id;
    IF s.deleted_at IS NOT NULL OR v.deleted_at IS NOT NULL OR v.statut NOT IN ('publiee', 'remplacee') THEN
        RAISE EXCEPTION 'VERSION_NON_PUBLIEE' USING ERRCODE = 'P0001';
    END IF;
    IF extract(isodow FROM NEW.date)::smallint <> s.jour
       OR NEW.date < v.date_debut OR NEW.date > coalesce(v.date_fin, y.date_fin) THEN
        RAISE EXCEPTION 'SEANCE_PAS_CE_JOUR' USING ERRCODE = 'P0001';
    END IF;
    IF pas_de_cours(s.classe_id, NEW.date, edt_demi(s.heure_debut)) IS NOT NULL THEN
        RAISE EXCEPTION 'JOUR_SANS_COURS_EDT' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.enseignant_remplacant_id = s.enseignant_id THEN
        RAISE EXCEPTION 'REMPLACANT_TITULAIRE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.absence_enseignant_id IS NOT NULL AND NOT EXISTS (
           SELECT 1 FROM absence_enseignant a WHERE a.id = NEW.absence_enseignant_id
              AND a.enseignant_id = s.enseignant_id AND a.date = NEW.date AND a.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'ABSENCE_AUTRE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.type = 'deplacement' THEN
        SELECT * INTO d FROM creneau WHERE id = NEW.nouveau_creneau_debut_id AND deleted_at IS NULL;
        SELECT * INTO f FROM creneau WHERE id = NEW.nouveau_creneau_fin_id AND deleted_at IS NULL;
        IF d.id IS NULL OR f.id IS NULL OR d.grille_id <> f.grille_id
           OR d.grille_id IS DISTINCT FROM edt_grille_de(s.classe_id) THEN
            RAISE EXCEPTION 'CRENEAU_HORS_GRILLE' USING ERRCODE = 'P0001';
        END IF;
        IF d.jour <> f.jour OR d.jour <> extract(isodow FROM NEW.nouvelle_date)::smallint
           OR d.heure_debut > f.heure_debut THEN
            RAISE EXCEPTION 'CRENEAUX_INCOHERENTS' USING ERRCODE = 'P0001';
        END IF;
        IF EXISTS (SELECT 1 FROM creneau p WHERE p.grille_id = d.grille_id AND p.jour = d.jour
                     AND p.deleted_at IS NULL AND p.type = 'pause'
                     AND p.heure_debut >= d.heure_debut AND p.heure_fin <= f.heure_fin) THEN
            RAISE EXCEPTION 'SEANCE_SUR_PAUSE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.nouvelle_date < y.date_debut OR NEW.nouvelle_date > y.date_fin THEN
            RAISE EXCEPTION 'DEPLACEMENT_HORS_ANNEE' USING ERRCODE = 'P0001';
        END IF;
        IF pas_de_cours(s.classe_id, NEW.nouvelle_date, edt_demi(d.heure_debut)) IS NOT NULL THEN
            RAISE EXCEPTION 'JOUR_SANS_COURS_EDT' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.nouvelle_date = NEW.date AND d.heure_debut = s.heure_debut AND f.heure_fin = s.heure_fin THEN
            RAISE EXCEPTION 'DEPLACEMENT_SUR_PLACE' USING ERRCODE = 'P0001';
        END IF;
        NEW.nouvelle_heure_debut := d.heure_debut;
        NEW.nouvelle_heure_fin := f.heure_fin;
    ELSE
        NEW.nouvelle_heure_debut := NULL;
        NEW.nouvelle_heure_fin := NULL;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER modification_seance_controle BEFORE INSERT OR UPDATE ON modification_seance
    FOR EACH ROW EXECUTE FUNCTION modification_seance_controler();

-- L'emploi du temps d'une date (D105) : les séances de la version qui vaut ce jour-là, moins
-- les jours sans cours, avec les modifications du jour ; plus les séances déplacées vers ce
-- jour. `etat` : prevue, annulation, remplacement, changement_salle, deplacement (partie
-- ailleurs) ou deplacee_ici. L'enseignant est celui qui fait la séance.
CREATE FUNCTION edt_du_jour(p_annee uuid, p_jour date)
RETURNS TABLE (seance_id uuid, modification_id uuid, etat text, classe_id uuid,
               attribution_id uuid, enseignant_id uuid, enseignant_prevu_id uuid,
               heure_debut time, heure_fin time, salle_id uuid, date_prevue date)
LANGUAGE sql STABLE AS $$
    SELECT s.id, m.id, coalesce(m.type, 'prevue'), s.classe_id, s.attribution_id,
           coalesce(m.enseignant_remplacant_id, s.enseignant_id), s.enseignant_id,
           s.heure_debut, s.heure_fin,
           coalesce(CASE WHEN m.type = 'changement_salle' THEN m.salle_id END, s.salle_id, c.salle_id),
           p_jour
      FROM version_emploi_du_temps v
      JOIN annee_scolaire y ON y.id = v.annee_scolaire_id
      JOIN seance s ON s.version_id = v.id AND s.deleted_at IS NULL
                   AND s.jour = extract(isodow FROM p_jour)::smallint
      JOIN classe c ON c.id = s.classe_id
      LEFT JOIN modification_seance m ON m.seance_id = s.id AND m.date = p_jour AND m.deleted_at IS NULL
     WHERE v.annee_scolaire_id = p_annee AND v.deleted_at IS NULL
       AND v.statut IN ('publiee', 'remplacee')
       AND p_jour BETWEEN v.date_debut AND coalesce(v.date_fin, y.date_fin)
       AND pas_de_cours(s.classe_id, p_jour, edt_demi(s.heure_debut)) IS NULL
    UNION ALL
    SELECT s.id, m.id, 'deplacee_ici', s.classe_id, s.attribution_id, s.enseignant_id,
           s.enseignant_id, m.nouvelle_heure_debut, m.nouvelle_heure_fin,
           coalesce(m.salle_id, s.salle_id, c.salle_id), m.date
      FROM modification_seance m
      JOIN seance s ON s.id = m.seance_id
      JOIN classe c ON c.id = s.classe_id
     WHERE m.annee_scolaire_id = p_annee AND m.deleted_at IS NULL AND m.type = 'deplacement'
       AND m.nouvelle_date = p_jour
$$;

-- Le premier conflit qu'une modification crée le jour où la séance a lieu, en clair, ou rien :
-- classe, enseignant (remplaçant compris) ou salle non partageable déjà pris, enseignant
-- indisponible ou absent (pour un remplacement ou un déplacement).
CREATE FUNCTION edt_conflit_de_modification(modification uuid) RETURNS text
LANGUAGE sql STABLE AS $$
    WITH m AS (
        SELECT x.*, s.classe_id FROM modification_seance x JOIN seance s ON s.id = x.seance_id
         WHERE x.id = modification AND x.deleted_at IS NULL AND x.type <> 'annulation'
    ), j AS (
        SELECT e.*, (SELECT CASE WHEN type = 'deplacement' THEN nouvelle_date ELSE date END FROM m) AS le_jour
          FROM m, edt_du_jour(m.annee_scolaire_id,
                              CASE WHEN m.type = 'deplacement' THEN m.nouvelle_date ELSE m.date END) e
         WHERE e.etat NOT IN ('annulation', 'deplacement')
    ), moi AS (
        SELECT * FROM j WHERE j.modification_id = modification
    )
    SELECT coalesce(
        (SELECT CASE
                    WHEN a.classe_id = b.classe_id THEN 'la classe ' || ca.nom || ' a déjà cours'
                    WHEN a.enseignant_id = b.enseignant_id THEN t.nom || ' ' || t.prenom || ' a déjà cours en ' || cb.nom
                    ELSE 'la salle ' || x.nom || ' est prise par ' || cb.nom
                END
           FROM moi a
           JOIN j b ON b.seance_id <> a.seance_id AND a.heure_debut < b.heure_fin AND b.heure_debut < a.heure_fin
           JOIN classe ca ON ca.id = a.classe_id
           JOIN classe cb ON cb.id = b.classe_id
           JOIN enseignant t ON t.id = a.enseignant_id
           LEFT JOIN salle x ON x.id = a.salle_id
          WHERE a.classe_id = b.classe_id OR a.enseignant_id = b.enseignant_id
             OR (a.salle_id = b.salle_id AND NOT x.partageable)
          ORDER BY b.heure_debut, b.seance_id
          LIMIT 1),
        (SELECT t.nom || ' ' || t.prenom || ' est indisponible'
           FROM moi a
           JOIN enseignant t ON t.id = a.enseignant_id
           JOIN indisponibilite_enseignant i ON i.enseignant_id = a.enseignant_id AND i.deleted_at IS NULL
                AND i.jour = extract(isodow FROM a.le_jour)::smallint
                AND i.heure_debut < a.heure_fin AND a.heure_debut < i.heure_fin
                AND a.le_jour BETWEEN coalesce(i.date_debut, '-infinity') AND coalesce(i.date_fin, 'infinity')
          WHERE (SELECT type FROM m) <> 'changement_salle'
          LIMIT 1),
        (SELECT t.nom || ' ' || t.prenom || ' est absent(e)'
           FROM moi a
           JOIN enseignant t ON t.id = a.enseignant_id
           JOIN absence_enseignant x ON x.enseignant_id = a.enseignant_id AND x.deleted_at IS NULL
                AND x.type = 'absence' AND x.date = a.le_jour AND x.demi_journee = edt_demi(a.heure_debut)
          WHERE (SELECT type FROM m) <> 'changement_salle'
          LIMIT 1))
$$;

-- Un remplacement, un déplacement ou un changement de salle qui crée un conflit est refusé
-- (vérifié à la validation : le service rend d'abord le conflit en clair).
CREATE FUNCTION modification_seance_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND edt_conflit_de_modification(NEW.id) IS NOT NULL THEN
        RAISE EXCEPTION 'CONFLIT_CE_JOUR' USING ERRCODE = 'P0001';
    END IF;
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER modification_seance_verification AFTER INSERT OR UPDATE ON modification_seance
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION modification_seance_verifier();
