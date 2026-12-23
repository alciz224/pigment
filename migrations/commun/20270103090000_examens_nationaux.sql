-- Examens nationaux (M11b ; section 15 de la référence, D107, D108, D111 ; D-048). L'État les
-- organise ; l'école ne les gère pas : elle recopie le relevé officiel des admis, et le relevé
-- fait passer la décision « en attente d'examen » à « admis ».

-- Le référentiel : un examen par niveau de fin de cycle (CEE, BEPC, BAC).
CREATE TABLE examen_national (
    id        uuid PRIMARY KEY,
    libelle   text NOT NULL CONSTRAINT examen_national_libelle_non_vide CHECK (btrim(libelle) <> ''),
    niveau_id uuid NOT NULL REFERENCES niveau (id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('examen_national');
SELECT outil_preparer_referentiel('examen_national');
CREATE UNIQUE INDEX examen_national_niveau_unique ON examen_national (niveau_id)
    WHERE deleted_at IS NULL AND actif;

-- Le relevé d'un admis, à l'école où il était inscrit l'année de l'examen. Pas de protection
-- de l'année : les résultats tombent souvent après sa clôture.
CREATE TABLE releve_examen_national (
    id                 uuid PRIMARY KEY,
    ecole_id           uuid NOT NULL,
    annee_scolaire_id  uuid NOT NULL,
    inscription_id     uuid NOT NULL,
    eleve_id           uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    examen_national_id uuid NOT NULL REFERENCES examen_national (id) ON DELETE RESTRICT,
    -- Recopiés du relevé, sans recalcul ; tous facultatifs.
    moyenne            numeric(5,2) CONSTRAINT releve_examen_national_moyenne_positive CHECK (moyenne >= 0),
    moyenne_sur        numeric(5,2) CONSTRAINT releve_examen_national_moyenne_sur_positive CHECK (moyenne_sur > 0),
    mention            text,
    numero_candidat    text,
    centre             text,
    reference_releve   text,
    CONSTRAINT releve_examen_national_moyenne_bareme CHECK (moyenne <= moyenne_sur),
    CONSTRAINT releve_examen_national_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT releve_examen_national_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('releve_examen_national');
-- Admis une fois à un examen.
CREATE UNIQUE INDEX releve_examen_national_unique ON releve_examen_national (eleve_id, examen_national_id)
    WHERE deleted_at IS NULL;

-- L'élève est celui de l'inscription ; l'inscription est au niveau de l'examen ; l'élève,
-- l'inscription et l'examen ne changent plus.
CREATE FUNCTION releve_examen_national_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i inscription%ROWTYPE;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.inscription_id <> OLD.inscription_id OR NEW.eleve_id <> OLD.eleve_id
           OR NEW.examen_national_id <> OLD.examen_national_id THEN
            RAISE EXCEPTION 'RELEVE_IDENTITE_FIGEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id;
    IF i.eleve_id <> NEW.eleve_id THEN
        RAISE EXCEPTION 'RELEVE_AUTRE_ELEVE' USING ERRCODE = 'P0001';
    END IF;
    IF i.niveau_id IS DISTINCT FROM (SELECT niveau_id FROM examen_national WHERE id = NEW.examen_national_id) THEN
        RAISE EXCEPTION 'RELEVE_AUTRE_NIVEAU' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER releve_examen_national_controle BEFORE INSERT OR UPDATE ON releve_examen_national
    FOR EACH ROW EXECUTE FUNCTION releve_examen_national_controler();

-- Les notes du relevé, par épreuve, dans l'ordre du relevé ; facultatives.
CREATE TABLE note_examen_national (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    releve_id         uuid NOT NULL,
    ordre             smallint NOT NULL CONSTRAINT note_examen_national_ordre_positif CHECK (ordre >= 1),
    libelle_epreuve   text NOT NULL
        CONSTRAINT note_examen_national_libelle_epreuve_non_vide CHECK (btrim(libelle_epreuve) <> ''),
    matiere_id        uuid REFERENCES matiere (id) ON DELETE RESTRICT,
    note              numeric(5,2) CONSTRAINT note_examen_national_note_positive CHECK (note >= 0),
    note_sur          numeric(5,2) CONSTRAINT note_examen_national_note_sur_positive CHECK (note_sur > 0),
    coefficient       numeric(5,2) CONSTRAINT note_examen_national_coefficient_positif CHECK (coefficient > 0),
    CONSTRAINT note_examen_national_bareme CHECK (note <= note_sur),
    CONSTRAINT note_examen_national_releve_fk FOREIGN KEY (releve_id, ecole_id)
        REFERENCES releve_examen_national (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('note_examen_national');
CREATE UNIQUE INDEX note_examen_national_ordre_unique ON note_examen_national (releve_id, ordre)
    WHERE deleted_at IS NULL;

-- Année clôturée : en plus des exceptions déjà admises, le relevé (D111) fait passer une
-- décision « redouble » à « admis » (le relevé prouve l'admission) et, retiré, remet « admis »
-- en attente d'examen. Seulement par le service des relevés (`pigment.releve`).
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    decision text[] := ARRAY['decision', 'niveau_suivant_id', 'serie_suivante_id', 'date_decision',
                             'observation', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_TABLE_NAME IN ('paiement', 'paiement_ligne', 'derogation_impaye') THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'decision_fin_annee'
           AND (to_jsonb(NEW) - decision) = (to_jsonb(OLD) - decision)
           AND ((to_jsonb(OLD) ->> 'decision' = 'en_attente_examen'
                 AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'redouble'))
                OR (current_setting('pigment.releve', true) = 'on'
                    AND ((to_jsonb(OLD) ->> 'decision' = 'redouble' AND to_jsonb(NEW) ->> 'decision' = 'admis')
                         OR (to_jsonb(OLD) ->> 'decision' = 'admis'
                             AND to_jsonb(NEW) ->> 'decision' = 'en_attente_examen')))) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
