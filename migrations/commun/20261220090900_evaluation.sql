-- Tranche T2 — Évaluations, sous-étape E1 : types d'évaluation, mentions, pondérations,
-- évaluations, notes (DATA_MODEL.md § 9, D-021 ; référence section 9).
-- D27, D28, D30, D31, D32, D40, D45, D53, D54, D97.
--
-- Tenu par la base :
--   * une évaluation tombe dans une période du calendrier du cycle de sa classe, ouverte ;
--   * une évaluation qui compte a un poids dans ce calendrier ;
--   * une note : valeur seulement si « notée », dans le barème, élève de la classe et inscrit
--     à la date, période ouverte, une seule par élève et évaluation ;
--   * « absent justifié » et « dispense » refusés jusqu'à l'assiduité (T4, D-021) ;
--   * une inscription notée ne change plus de classe et ne se supprime pas (D97, D22) ;
--   * une évaluation notée, une attribution évaluée, un poids utilisé ne se retirent pas.

-- Référentiels nationaux (D28, D45) -------------------------------------------------
CREATE TABLE type_evaluation (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT type_evaluation_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('type_evaluation');
SELECT outil_preparer_referentiel('type_evaluation');

-- Seuil en pourcentage de la base de notation : 70 % vaut 14/20 comme 7/10 (D45).
CREATE TABLE mention (
    id        uuid PRIMARY KEY,
    libelle   text NOT NULL CONSTRAINT mention_libelle_non_vide CHECK (btrim(libelle) <> ''),
    seuil_min numeric(5,2) NOT NULL CONSTRAINT mention_seuil_valide CHECK (seuil_min BETWEEN 0 AND 100),
    ordre     smallint NOT NULL
);
SELECT outil_preparer_table('mention');
SELECT outil_preparer_referentiel('mention');
CREATE UNIQUE INDEX mention_seuil_unique ON mention (seuil_min) WHERE deleted_at IS NULL AND actif;
CREATE UNIQUE INDEX mention_ordre_unique ON mention (ordre) WHERE deleted_at IS NULL AND actif;

-- Cibles des clés composites ----------------------------------------------------------
ALTER TABLE classe ADD CONSTRAINT classe_id_cycle_unique UNIQUE (id, ecole_id, annee_scolaire_id, cycle_id);
ALTER TABLE calendrier ADD CONSTRAINT calendrier_id_cycle_unique UNIQUE (id, annee_scolaire_id, cycle_id);
ALTER TABLE calendrier_periode ADD CONSTRAINT calendrier_periode_id_calendrier_unique UNIQUE (id, calendrier_id);
ALTER TABLE attribution ADD CONSTRAINT attribution_id_classe_unique
    UNIQUE (id, ecole_id, annee_scolaire_id, classe_id);

-- Pondération : poids d'un type d'évaluation dans un calendrier (D28, D41) ------------
CREATE TABLE ponderation (
    id                 uuid PRIMARY KEY,
    ecole_id           uuid NOT NULL,
    annee_scolaire_id  uuid NOT NULL,
    calendrier_id      uuid NOT NULL,
    type_evaluation_id uuid NOT NULL REFERENCES type_evaluation (id) ON DELETE RESTRICT,
    poids              numeric(5,2) NOT NULL CONSTRAINT ponderation_poids_positif CHECK (poids > 0),
    CONSTRAINT ponderation_calendrier_fk FOREIGN KEY (calendrier_id, ecole_id, annee_scolaire_id)
        REFERENCES calendrier (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('ponderation');
SELECT outil_proteger_annee('ponderation');
CREATE UNIQUE INDEX ponderation_unique ON ponderation (calendrier_id, type_evaluation_id)
    WHERE deleted_at IS NULL;

-- Évaluation (D30, D109) ---------------------------------------------------------------
-- [ADAPTATION] classe, cycle et calendrier recopiés : « la période est celle du calendrier du
-- cycle de la classe, même année » devient une suite de clés composites.
CREATE TABLE evaluation (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    classe_id             uuid NOT NULL,
    cycle_id              uuid NOT NULL,
    calendrier_id         uuid NOT NULL,
    calendrier_periode_id uuid NOT NULL,
    attribution_id        uuid NOT NULL,
    -- L'auteur : ne change pas si l'enseignant de l'attribution est remplacé (D30).
    enseignant_id         uuid NOT NULL,
    type_evaluation_id    uuid NOT NULL REFERENCES type_evaluation (id) ON DELETE RESTRICT,
    libelle               text NOT NULL CONSTRAINT evaluation_libelle_non_vide CHECK (btrim(libelle) <> ''),
    date                  date NOT NULL,
    note_sur              numeric(5,2) NOT NULL CONSTRAINT evaluation_note_sur_positive CHECK (note_sur > 0),
    compte_dans_moyenne   boolean NOT NULL DEFAULT true,
    CONSTRAINT evaluation_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id, cycle_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT evaluation_calendrier_fk FOREIGN KEY (calendrier_id, annee_scolaire_id, cycle_id)
        REFERENCES calendrier (id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT evaluation_periode_fk FOREIGN KEY (calendrier_periode_id, calendrier_id)
        REFERENCES calendrier_periode (id, calendrier_id) ON DELETE RESTRICT,
    CONSTRAINT evaluation_attribution_fk FOREIGN KEY (attribution_id, ecole_id, annee_scolaire_id, classe_id)
        REFERENCES attribution (id, ecole_id, annee_scolaire_id, classe_id) ON DELETE RESTRICT,
    CONSTRAINT evaluation_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT evaluation_id_classe_unique UNIQUE (id, ecole_id, annee_scolaire_id, classe_id)
);
SELECT outil_preparer_table('evaluation');
SELECT outil_proteger_annee('evaluation');
CREATE INDEX evaluation_classe_periode ON evaluation (classe_id, calendrier_periode_id)
    WHERE deleted_at IS NULL;

-- Note (D27, D31) --------------------------------------------------------------------
-- [ADAPTATION] classe recopiée de l'évaluation (clé composite) ; aucune ligne « non saisie »
-- créée d'avance : une note absente est « non saisie ».
CREATE TABLE note (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    classe_id         uuid NOT NULL,
    evaluation_id     uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    statut            text NOT NULL DEFAULT 'non_saisie' CONSTRAINT note_statut_valide CHECK (statut IN
                          ('non_saisie', 'notee', 'absent', 'absent_justifie', 'dispense')),
    valeur            numeric(5,2) CONSTRAINT note_valeur_positive CHECK (valeur >= 0),
    CONSTRAINT note_valeur_coherente CHECK ((statut = 'notee') = (valeur IS NOT NULL)),
    CONSTRAINT note_evaluation_fk FOREIGN KEY (evaluation_id, ecole_id, annee_scolaire_id, classe_id)
        REFERENCES evaluation (id, ecole_id, annee_scolaire_id, classe_id) ON DELETE RESTRICT,
    CONSTRAINT note_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('note');
SELECT outil_proteger_annee('note');
CREATE UNIQUE INDEX note_unique ON note (evaluation_id, inscription_id) WHERE deleted_at IS NULL;
CREATE INDEX note_inscription ON note (inscription_id) WHERE deleted_at IS NULL;

-- Une évaluation : dans sa période, période ouverte, type pondéré si elle compte, barème
-- au-dessus des notes déjà saisies ; supprimée seulement sans note.
CREATE FUNCTION evaluation_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    p calendrier_periode%ROWTYPE;
BEGIN
    SELECT * INTO p FROM calendrier_periode WHERE id = NEW.calendrier_periode_id FOR SHARE;
    IF p.cloturee THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        IF TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM note WHERE evaluation_id = NEW.id AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'EVALUATION_NOTEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.date < p.date_debut OR NEW.date > p.date_fin THEN
        RAISE EXCEPTION 'EVALUATION_HORS_PERIODE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.compte_dans_moyenne
       AND NOT EXISTS (SELECT 1 FROM ponderation
                        WHERE calendrier_id = NEW.calendrier_id
                          AND type_evaluation_id = NEW.type_evaluation_id
                          AND deleted_at IS NULL FOR SHARE) THEN
        RAISE EXCEPTION 'TYPE_NON_PONDERE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.note_sur < OLD.note_sur
       AND EXISTS (SELECT 1 FROM note WHERE evaluation_id = NEW.id AND deleted_at IS NULL
                     AND valeur > NEW.note_sur) THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER evaluation_controle BEFORE INSERT OR UPDATE ON evaluation
    FOR EACH ROW EXECUTE FUNCTION evaluation_controler();

-- Une note : période ouverte, barème, élève de la classe inscrit à la date, justifications
-- refusées jusqu'à T4. L'évaluation et l'inscription sont lues verrouillées en partage : une
-- clôture de période ou un déplacement d'élève attend la saisie, ou la saisie l'attend.
CREATE FUNCTION note_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    e evaluation%ROWTYPE;
    i inscription%ROWTYPE;
BEGIN
    SELECT * INTO e FROM evaluation WHERE id = NEW.evaluation_id FOR SHARE;
    IF (SELECT cloturee FROM calendrier_periode WHERE id = e.calendrier_periode_id FOR SHARE) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF e.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'EVALUATION_SUPPRIMEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'absent_justifie' THEN
        RAISE EXCEPTION 'JUSTIFICATION_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'dispense' THEN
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
CREATE TRIGGER note_controle BEFORE INSERT OR UPDATE ON note
    FOR EACH ROW EXECUTE FUNCTION note_controler();

-- D97, D22 : une inscription notée ne change plus de classe et ne se supprime pas.
CREATE FUNCTION inscription_garder_notes() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.classe_id IS DISTINCT FROM OLD.classe_id
        OR (NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL))
       AND EXISTS (SELECT 1 FROM note WHERE inscription_id = OLD.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'INSCRIPTION_NOTEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER inscription_notes BEFORE UPDATE ON inscription
    FOR EACH ROW EXECUTE FUNCTION inscription_garder_notes();

-- Une attribution évaluée ne se retire pas (l'enseignant peut être remplacé).
CREATE FUNCTION attribution_garder_evaluations() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
       AND EXISTS (SELECT 1 FROM evaluation WHERE attribution_id = OLD.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'ATTRIBUTION_EVALUEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER attribution_evaluations BEFORE UPDATE ON attribution
    FOR EACH ROW EXECUTE FUNCTION attribution_garder_evaluations();

-- Un poids utilisé par une évaluation qui compte ne se retire pas.
CREATE FUNCTION ponderation_garder_evaluations() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
       AND EXISTS (SELECT 1 FROM evaluation
                    WHERE calendrier_id = OLD.calendrier_id
                      AND type_evaluation_id = OLD.type_evaluation_id
                      AND compte_dans_moyenne AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'PONDERATION_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER ponderation_evaluations BEFORE UPDATE ON ponderation
    FOR EACH ROW EXECUTE FUNCTION ponderation_garder_evaluations();
