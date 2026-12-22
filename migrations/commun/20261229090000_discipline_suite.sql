-- Discipline, deuxième partie (T7 D2, D-043) : DATA_MODEL.md « Mise en œuvre de T7 D2 ».
-- Reprend D118 (note de conduite), D119 (seuils d'alerte), D121 (archivage), D122
-- (exclusion sur le bulletin et les évaluations), D120 (sanctions sur le bulletin).

-- --- Réglages de l'année (section 16) ------------------------------------------------------
ALTER TABLE annee_scolaire
    ADD COLUMN note_conduite_active boolean NOT NULL DEFAULT false,
    ADD COLUMN note_conduite_compte_moyenne boolean NOT NULL DEFAULT false,
    ADD COLUMN coefficient_conduite numeric(5,2),
    ADD COLUMN evaluation_pendant_exclusion text NOT NULL DEFAULT 'exclue'
        CONSTRAINT annee_scolaire_evaluation_pendant_exclusion_valide
        CHECK (evaluation_pendant_exclusion IN ('exclue', 'absent')),
    ADD COLUMN afficher_sanctions_bulletin boolean NOT NULL DEFAULT false,
    -- Comptée dans la moyenne : active, avec un coefficient positif ; sinon pas de coefficient.
    ADD CONSTRAINT annee_scolaire_conduite_coherente CHECK (
        note_conduite_compte_moyenne = (coefficient_conduite IS NOT NULL)
        AND (NOT note_conduite_compte_moyenne OR note_conduite_active)
        AND (coefficient_conduite IS NULL OR coefficient_conduite > 0));

-- --- Note de conduite (D118) --------------------------------------------------------------
CREATE TABLE note_conduite (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    inscription_id        uuid NOT NULL,
    calendrier_periode_id uuid NOT NULL REFERENCES calendrier_periode (id) ON DELETE RESTRICT,
    valeur                numeric(4,2) NOT NULL CONSTRAINT note_conduite_valeur_positive CHECK (valeur >= 0),
    appreciation          text CONSTRAINT note_conduite_appreciation_courte
                              CHECK (char_length(appreciation) <= 500),
    saisie_par            uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT note_conduite_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT note_conduite_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('note_conduite');
SELECT outil_proteger_annee('note_conduite');
CREATE UNIQUE INDEX note_conduite_unique ON note_conduite (inscription_id, calendrier_periode_id)
    WHERE deleted_at IS NULL;

-- Active pour l'année ; élève réparti ; période du calendrier de son cycle, pas fermée pour
-- sa classe ; valeur dans la base de notation.
CREATE FUNCTION note_conduite_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i inscription%ROWTYPE;
    base numeric;
BEGIN
    IF NOT (SELECT note_conduite_active FROM annee_scolaire WHERE id = NEW.annee_scolaire_id) THEN
        RAISE EXCEPTION 'CONDUITE_INACTIVE' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.classe_id IS NULL THEN
        RAISE EXCEPTION 'ELEVE_NON_REPARTI' USING ERRCODE = 'P0001';
    END IF;
    SELECT k.base_notation INTO base
      FROM calendrier_periode cp JOIN calendrier k ON k.id = cp.calendrier_id
      JOIN classe c ON c.id = i.classe_id
     WHERE cp.id = NEW.calendrier_periode_id AND k.cycle_id = c.cycle_id
       AND k.annee_scolaire_id = NEW.annee_scolaire_id;
    IF base IS NULL THEN
        RAISE EXCEPTION 'PERIODE_AUTRE_CALENDRIER' USING ERRCODE = 'P0001';
    END IF;
    IF outil_periode_fermee(NEW.calendrier_periode_id, i.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.valeur > base THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER note_conduite_controle BEFORE INSERT OR UPDATE ON note_conduite
    FOR EACH ROW EXECUTE FUNCTION note_conduite_controler();

-- --- Seuils d'alerte (D119) ---------------------------------------------------------------
CREATE TABLE seuil_alerte_discipline (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    type_faute_id     uuid,
    categorie         text CONSTRAINT seuil_alerte_discipline_categorie_valide
                          CHECK (categorie IN ('comportement', 'violence', 'absence', 'retard',
                                               'tricherie', 'degradation', 'autre')),
    nombre            smallint NOT NULL CONSTRAINT seuil_alerte_discipline_nombre_positif CHECK (nombre > 0),
    portee            text NOT NULL CONSTRAINT seuil_alerte_discipline_portee_valide
                          CHECK (portee IN ('periode', 'annee')),
    actif             boolean NOT NULL DEFAULT true,
    -- Un type, ou une catégorie, ou rien (toutes les fautes) ; jamais les deux.
    CONSTRAINT seuil_alerte_discipline_cible_coherente CHECK (type_faute_id IS NULL OR categorie IS NULL),
    CONSTRAINT seuil_alerte_discipline_type_fk FOREIGN KEY (type_faute_id, ecole_id)
        REFERENCES type_faute (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT seuil_alerte_discipline_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('seuil_alerte_discipline');
SELECT outil_proteger_annee('seuil_alerte_discipline');
CREATE UNIQUE INDEX seuil_alerte_discipline_unique ON seuil_alerte_discipline
    (annee_scolaire_id, coalesce(type_faute_id, '00000000-0000-0000-0000-000000000000'::uuid),
     coalesce(categorie, ''), portee)
    WHERE deleted_at IS NULL;

-- --- Bulletin : conduite, jours d'exclusion, sanctions (D118, D120, D122) ------------------
ALTER TABLE bulletin
    ADD COLUMN note_conduite numeric(4,2),
    ADD COLUMN jours_exclusion integer NOT NULL DEFAULT 0
        CONSTRAINT bulletin_jours_exclusion_positif CHECK (jours_exclusion >= 0),
    ADD COLUMN sanctions jsonb;

-- La ligne « Conduite » n'a pas de matière ; une au plus par bulletin.
ALTER TABLE bulletin_ligne
    ALTER COLUMN matiere_id DROP NOT NULL,
    ADD COLUMN conduite boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT bulletin_ligne_conduite_coherente CHECK (conduite = (matiere_id IS NULL));
CREATE UNIQUE INDEX bulletin_ligne_conduite_unique ON bulletin_ligne (bulletin_id)
    WHERE conduite AND deleted_at IS NULL;

-- Les nouvelles copies sont figées comme le reste (D43). Reprend la dernière version de la
-- fonction (`assiduite_justification` : compteurs d'absences D56) et y ajoute les colonnes.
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
        NEW.absences_justifiees, NEW.absences_non_justifiees, NEW.retards, NEW.departs_anticipes,
        NEW.note_conduite, NEW.jours_exclusion, NEW.sanctions)
       IS DISTINCT FROM
       (OLD.inscription_id, OLD.classe_id, OLD.cycle_id, OLD.calendrier_id, OLD.calendrier_periode_id,
        OLD.base_notation, OLD.moyenne_generale, OLD.rang, OLD.effectif_classe, OLD.moyenne_classe,
        OLD.moyenne_max, OLD.moyenne_min, OLD.mention_id, OLD.date_generation, OLD.deleted_at,
        OLD.absences_justifiees, OLD.absences_non_justifiees, OLD.retards, OLD.departs_anticipes,
        OLD.note_conduite, OLD.jours_exclusion, OLD.sanctions) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION bulletin_ligne_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (SELECT statut FROM bulletin WHERE id = NEW.bulletin_id FOR SHARE) = 'annule' THEN
        RAISE EXCEPTION 'BULLETIN_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE'
       AND (NEW.bulletin_id, NEW.matiere_id, NEW.programme_id, NEW.libelle, NEW.coefficient, NEW.moyenne,
            NEW.compte_dans_moyenne, NEW.rang_matiere, NEW.moyenne_classe_matiere, NEW.enseignant_nom,
            NEW.deleted_at, NEW.conduite)
           IS DISTINCT FROM
           (OLD.bulletin_id, OLD.matiere_id, OLD.programme_id, OLD.libelle, OLD.coefficient, OLD.moyenne,
            OLD.compte_dans_moyenne, OLD.rang_matiere, OLD.moyenne_classe_matiere, OLD.enseignant_nom,
            OLD.deleted_at, OLD.conduite) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- D122 : jours de cours d'exclusion temporaire de l'élève (toute sa chaîne) entre deux dates.
CREATE FUNCTION jours_exclusion(inscription uuid, classe uuid, du date, au date) RETURNS integer
LANGUAGE sql STABLE AS $$
    SELECT coalesce(sum(jours_de_cours(classe, greatest(s.date_debut, du), least(s.date_fin, au))), 0)::integer
      FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
     WHERE s.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
       AND t.nature = 'exclusion_temporaire' AND s.statut = 'prononcee' AND s.deleted_at IS NULL
       AND s.date_debut <= au AND s.date_fin >= du
$$;

-- --- Évaluations manquées pendant une exclusion (D122, complète D53) ------------------------
-- « Absent justifié » s'appuie sur une absence justifiée, ou sur une exclusion temporaire de
-- ce jour-là si l'école a choisi `exclue`.
CREATE FUNCTION absent_justifie_permis(inscription uuid, jour date) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT absence_justifiee_le(inscription, jour)
        OR (exclu_ce_jour_la(inscription, jour)
            AND (SELECT a.evaluation_pendant_exclusion = 'exclue'
                   FROM inscription i JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
                  WHERE i.id = inscription))
$$;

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
       AND NOT absent_justifie_permis(NEW.inscription_id, e.date) THEN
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

-- --- Archivage (D121) ---------------------------------------------------------------------
-- La discipline d'une année est archivée dès qu'une année suivante de l'école est clôturée.
CREATE FUNCTION discipline_archivee(annee uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM annee_scolaire a JOIN annee_scolaire s ON s.ecole_id = a.ecole_id
                    WHERE a.id = annee AND s.date_debut > a.date_fin AND s.statut = 'cloturee'
                      AND s.deleted_at IS NULL)
$$;
