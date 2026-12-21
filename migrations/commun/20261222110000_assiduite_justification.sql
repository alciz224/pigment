-- Assiduité, sous-étape A2 (DATA_MODEL.md § 10 ; D50 à D57, D-028, D-030) : justifications,
-- dispenses, absences des enseignants, notes appuyées, compteurs du bulletin.

-- --- Fonctions partagées ------------------------------------------------------------------

-- L'inscription et celles dont elle descend dans l'année (D21, D33 : changements de classe).
CREATE FUNCTION inscriptions_de_la_chaine(inscription uuid) RETURNS SETOF uuid
LANGUAGE sql STABLE AS $$
    WITH RECURSIVE chaine (id) AS (
        SELECT inscription
        UNION ALL
        SELECT i.inscription_origine_id
          FROM chaine c JOIN inscription i ON i.id = c.id
         WHERE i.inscription_origine_id IS NOT NULL)
    SELECT id FROM chaine
$$;

-- La période du calendrier de la classe (son cycle) qui contient ce jour-là.
CREATE FUNCTION periode_de_la_classe(classe uuid, jour date) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT p.id
      FROM classe c
      JOIN calendrier k ON k.annee_scolaire_id = c.annee_scolaire_id AND k.cycle_id = c.cycle_id
                       AND k.deleted_at IS NULL
      JOIN calendrier_periode p ON p.calendrier_id = k.id AND p.deleted_at IS NULL
     WHERE c.id = classe AND jour BETWEEN p.date_debut AND p.date_fin
     ORDER BY p.date_debut
     LIMIT 1
$$;

-- Une absence (ou un départ anticipé) justifiée de l'élève ce jour-là (D53, D59).
CREATE FUNCTION absence_justifiee_le(inscription uuid, jour date) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM absence a
                    WHERE a.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
                      AND a.date = jour AND a.statut = 'justifiee'
                      AND a.type IN ('absence', 'depart_anticipe') AND a.deleted_at IS NULL)
$$;

-- --- Justifier : une décision ne se défait pas, une période close ne se touche plus -------

CREATE FUNCTION absence_garder_decision() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    periode uuid;
BEGIN
    IF NEW.statut IS NOT DISTINCT FROM OLD.statut THEN
        RETURN NEW;
    END IF;
    -- D50 : une absence ne redevient jamais « non justifiée » (refuser reste tracé).
    IF NEW.statut = 'non_justifiee' THEN
        RAISE EXCEPTION 'ABSENCE_DEJA_DECIDEE' USING ERRCODE = 'P0001';
    END IF;
    -- D51 : jamais après la clôture de la période, sauf réouverture pour la classe.
    periode := periode_de_la_classe(NEW.classe_id, NEW.date);
    IF periode IS NOT NULL AND outil_periode_fermee(periode, NEW.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER absence_decision BEFORE UPDATE ON absence
    FOR EACH ROW EXECUTE FUNCTION absence_garder_decision();

-- --- Départ signalé hors appel (D59) ----------------------------------------------------
-- Un départ signalé pendant la journée (surveillant, enseignant) n'est pas une ligne de
-- l'appel : refaire l'appel, même arrivé plus tard d'un téléphone hors ligne, ne le retire pas.
ALTER TABLE absence
    ADD COLUMN signale_hors_appel boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT absence_hors_appel_depart CHECK (NOT signale_hors_appel OR type = 'depart_anticipe');

-- --- Dispenses (D54) -----------------------------------------------------------------------
CREATE TABLE dispense (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    matiere_id        uuid NOT NULL REFERENCES matiere (id) ON DELETE RESTRICT,
    date_debut        date NOT NULL,
    date_fin          date NOT NULL,
    motif             text NOT NULL CONSTRAINT dispense_motif_non_vide CHECK (btrim(motif) <> ''),
    justificatif      text NOT NULL CONSTRAINT dispense_justificatif_valide
                          CHECK (justificatif IN ('certificat_medical', 'mot_tuteur', 'convocation', 'autre')),
    accordee_par      uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT dispense_dates_ordre CHECK (date_fin >= date_debut),
    CONSTRAINT dispense_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('dispense');
SELECT outil_proteger_annee('dispense');
CREATE INDEX dispense_inscription ON dispense (inscription_id) WHERE deleted_at IS NULL;

-- Une dispense de l'élève qui couvre cette matière ce jour-là (D54).
CREATE FUNCTION dispense_couvre(inscription uuid, matiere uuid, jour date) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM dispense d
                    WHERE d.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
                      AND d.matiere_id = matiere AND jour BETWEEN d.date_debut AND d.date_fin
                      AND d.deleted_at IS NULL)
$$;


CREATE FUNCTION dispense_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i inscription%ROWTYPE;
BEGIN
    -- Retirée ou raccourcie : aucune note « dispensé » ne doit rester sans appui.
    IF TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL AND EXISTS (
               SELECT 1 FROM note n
                 JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
                 JOIN attribution a ON a.id = e.attribution_id
                 JOIN programme p ON p.id = a.programme_id
                WHERE n.statut = 'dispense' AND n.deleted_at IS NULL
                  AND p.matiere_id = OLD.matiere_id
                  AND e.date BETWEEN OLD.date_debut AND OLD.date_fin
                  AND OLD.inscription_id IN (SELECT inscriptions_de_la_chaine(n.inscription_id))
                  AND NOT dispense_couvre(n.inscription_id, p.matiere_id, e.date)) THEN
        RAISE EXCEPTION 'DISPENSE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF NEW.date_debut < i.date_entree OR NEW.date_fin > i.date_sortie THEN
        RAISE EXCEPTION 'DISPENSE_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM classe c JOIN programme p
                       ON p.annee_scolaire_id = c.annee_scolaire_id AND p.niveau_id = c.niveau_id
                      AND (p.serie_id IS NULL OR p.serie_id = c.serie_id) AND p.deleted_at IS NULL
                    WHERE c.id = i.classe_id AND p.matiere_id = NEW.matiere_id) THEN
        RAISE EXCEPTION 'MATIERE_HORS_PROGRAMME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
-- AFTER : la note qui s'appuie sur la dispense est vérifiée une fois celle-ci retirée.
CREATE CONSTRAINT TRIGGER dispense_controle AFTER INSERT OR UPDATE ON dispense
    FOR EACH ROW EXECUTE FUNCTION dispense_controler();

-- --- Absences des enseignants (D55) ---------------------------------------------------------
CREATE TABLE absence_enseignant (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    enseignant_id     uuid NOT NULL,
    date              date NOT NULL,
    demi_journee      text NOT NULL CONSTRAINT absence_enseignant_demi_journee_valide
                          CHECK (demi_journee IN ('matin', 'apres_midi')),
    type              text NOT NULL DEFAULT 'absence' CONSTRAINT absence_enseignant_type_valide
                          CHECK (type IN ('absence', 'retard')),
    minutes_retard    smallint CONSTRAINT absence_enseignant_minutes_retard_positif CHECK (minutes_retard > 0),
    statut            text NOT NULL DEFAULT 'non_justifiee' CONSTRAINT absence_enseignant_statut_valide
                          CHECK (statut IN ('non_justifiee', 'en_attente', 'justifiee', 'refusee')),
    motif_absence_id  uuid REFERENCES motif_absence (id) ON DELETE RESTRICT,
    commentaire       text CONSTRAINT absence_enseignant_commentaire_non_vide CHECK (btrim(commentaire) <> ''),
    saisie_par        uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    decidee_par       uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    decidee_le        timestamptz,
    CONSTRAINT absence_enseignant_minutes_coherentes CHECK ((type = 'retard') = (minutes_retard IS NOT NULL)),
    CONSTRAINT absence_enseignant_motif_requis CHECK (
        statut NOT IN ('en_attente', 'justifiee') OR motif_absence_id IS NOT NULL),
    CONSTRAINT absence_enseignant_decision_coherente CHECK (
        (statut IN ('justifiee', 'refusee')) = (decidee_par IS NOT NULL)
        AND (decidee_par IS NULL) = (decidee_le IS NULL)),
    CONSTRAINT absence_enseignant_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT absence_enseignant_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('absence_enseignant');
SELECT outil_proteger_annee('absence_enseignant');
CREATE UNIQUE INDEX absence_enseignant_unique ON absence_enseignant (enseignant_id, date, demi_journee)
    WHERE deleted_at IS NULL;
CREATE INDEX absence_enseignant_annee ON absence_enseignant (annee_scolaire_id, date)
    WHERE deleted_at IS NULL;

CREATE FUNCTION absence_enseignant_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NOT EXISTS (
           SELECT 1 FROM annee_scolaire a
            WHERE a.id = NEW.annee_scolaire_id AND NEW.date BETWEEN a.date_debut AND a.date_fin) THEN
        RAISE EXCEPTION 'ABSENCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.statut <> OLD.statut AND NEW.statut = 'non_justifiee' THEN
        RAISE EXCEPTION 'ABSENCE_DEJA_DECIDEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER absence_enseignant_controle BEFORE INSERT OR UPDATE ON absence_enseignant
    FOR EACH ROW EXECUTE FUNCTION absence_enseignant_controler();

-- --- Compteurs (D56, D58, D172) ---------------------------------------------------------------
-- En demi-journées : une journée entière vaut deux ; en mode par cours, une demi-journée
-- compte dès qu'un cours y est manqué, et n'est justifiée que si toutes ses absences le sont ;
-- `en_attente` et `refusee` comptent comme non justifiées (D50). Retards et départs se
-- comptent à l'unité. Les jours déclarés sans cours après coup ne comptent plus (D172).
CREATE FUNCTION compteurs_absences(inscription uuid, du date, au date)
RETURNS TABLE (absences_justifiees integer, absences_non_justifiees integer,
               retards integer, departs_anticipes integer)
LANGUAGE sql STABLE AS $$
    WITH lignes AS (
        SELECT a.date, a.demi_journee, a.type, a.statut
          FROM absence a
         WHERE a.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
           AND a.date BETWEEN du AND au AND a.deleted_at IS NULL
           AND pas_de_cours(a.classe_id, a.date, a.demi_journee) IS NULL),
    demis AS (
        SELECT CASE WHEN demi_journee = 'journee' THEN 2 ELSE 1 END AS poids,
               bool_and(statut = 'justifiee') AS justifiee
          FROM lignes WHERE type = 'absence'
         GROUP BY date, demi_journee)
    SELECT coalesce((SELECT sum(poids) FROM demis WHERE justifiee), 0)::integer,
           coalesce((SELECT sum(poids) FROM demis WHERE NOT justifiee), 0)::integer,
           (SELECT count(*) FROM lignes WHERE type = 'retard')::integer,
           (SELECT count(*) FROM lignes WHERE type = 'depart_anticipe')::integer
$$;

ALTER TABLE bulletin
    ADD COLUMN absences_justifiees integer NOT NULL DEFAULT 0
        CONSTRAINT bulletin_absences_justifiees_positif CHECK (absences_justifiees >= 0),
    ADD COLUMN absences_non_justifiees integer NOT NULL DEFAULT 0
        CONSTRAINT bulletin_absences_non_justifiees_positif CHECK (absences_non_justifiees >= 0),
    ADD COLUMN retards integer NOT NULL DEFAULT 0
        CONSTRAINT bulletin_retards_positif CHECK (retards >= 0),
    ADD COLUMN departs_anticipes integer NOT NULL DEFAULT 0
        CONSTRAINT bulletin_departs_anticipes_positif CHECK (departs_anticipes >= 0);

-- Les compteurs sont figés avec le reste du bulletin.
CREATE OR REPLACE FUNCTION bulletin_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.statut <> 'valide' OR NOT outil_periode_fermee(NEW.calendrier_periode_id, NEW.classe_id) THEN
            RAISE EXCEPTION 'PERIODE_NON_CLOTUREE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.statut = 'annule' THEN
        RAISE EXCEPTION 'BULLETIN_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.inscription_id, NEW.classe_id, NEW.cycle_id, NEW.calendrier_id, NEW.calendrier_periode_id,
        NEW.base_notation, NEW.moyenne_generale, NEW.rang, NEW.effectif_classe, NEW.moyenne_classe,
        NEW.moyenne_max, NEW.moyenne_min, NEW.mention_id, NEW.date_generation, NEW.deleted_at,
        NEW.absences_justifiees, NEW.absences_non_justifiees, NEW.retards, NEW.departs_anticipes)
       IS DISTINCT FROM
       (OLD.inscription_id, OLD.classe_id, OLD.cycle_id, OLD.calendrier_id, OLD.calendrier_periode_id,
        OLD.base_notation, OLD.moyenne_generale, OLD.rang, OLD.effectif_classe, OLD.moyenne_classe,
        OLD.moyenne_max, OLD.moyenne_min, OLD.mention_id, OLD.date_generation, OLD.deleted_at,
        OLD.absences_justifiees, OLD.absences_non_justifiees, OLD.retards, OLD.departs_anticipes) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- --- Notes appuyées sur l'assiduité (D53, D54 ; lève le refus « jusqu'à T4 » de D-021) ----
CREATE OR REPLACE FUNCTION note_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    e evaluation%ROWTYPE;
    i inscription%ROWTYPE;
BEGIN
    SELECT * INTO e FROM evaluation WHERE id = NEW.evaluation_id FOR SHARE;
    IF outil_periode_fermee(e.calendrier_periode_id, e.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF e.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'EVALUATION_SUPPRIMEE' USING ERRCODE = 'P0001';
    END IF;
    -- Vérifié à l'écriture du statut seulement : un justificatif refusé ensuite ne défait
    -- pas la note, sa requalification est proposée (D53).
    IF NEW.statut = 'absent_justifie'
       AND (TG_OP = 'INSERT' OR OLD.statut IS DISTINCT FROM NEW.statut OR OLD.deleted_at IS NOT NULL)
       AND NOT absence_justifiee_le(NEW.inscription_id, e.date) THEN
        RAISE EXCEPTION 'JUSTIFICATION_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'dispense'
       AND NOT dispense_couvre(NEW.inscription_id,
                               (SELECT p.matiere_id FROM attribution a JOIN programme p ON p.id = a.programme_id
                                 WHERE a.id = e.attribution_id),
                               e.date) THEN
        RAISE EXCEPTION 'DISPENSE_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.valeur > e.note_sur THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.classe_id IS DISTINCT FROM NEW.classe_id OR i.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'ELEVE_AUTRE_CLASSE' USING ERRCODE = 'P0001';
    END IF;
    IF e.date < i.date_entree OR e.date > i.date_sortie THEN
        RAISE EXCEPTION 'NOTE_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
