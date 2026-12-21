-- Tranche T2, sous-étape E3 : décisions de fin d'année et clôture de l'année (D34, D42, D44,
-- D97 ; D-021).

CREATE TABLE decision_fin_annee (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    decision          text NOT NULL CONSTRAINT decision_fin_annee_decision_valide
                          CHECK (decision IN ('admis', 'redouble', 'en_attente_examen')),
    -- Figés à la décision ; la base dit sur combien (le niveau scolaire s'en sert en pourcentage).
    base_notation     numeric(4,2) NOT NULL CONSTRAINT decision_fin_annee_base_positive CHECK (base_notation > 0),
    moyenne_annuelle  numeric(6,2),
    rang_annuel       integer CONSTRAINT decision_fin_annee_rang_positif CHECK (rang_annuel >= 1),
    niveau_suivant_id uuid REFERENCES niveau (id) ON DELETE RESTRICT,
    serie_suivante_id uuid,
    date_decision     date NOT NULL,
    observation       text,
    CONSTRAINT decision_fin_annee_classement_coherent CHECK (moyenne_annuelle IS NOT NULL OR rang_annuel IS NULL),
    -- En attente d'examen : le niveau viendra avec le résultat ; redoublement : un niveau.
    CONSTRAINT decision_fin_annee_niveau_coherent CHECK (
        CASE decision WHEN 'en_attente_examen' THEN niveau_suivant_id IS NULL
                      WHEN 'redouble' THEN niveau_suivant_id IS NOT NULL
                      ELSE true END),
    CONSTRAINT decision_fin_annee_serie_fk FOREIGN KEY (niveau_suivant_id, serie_suivante_id)
        REFERENCES niveau_serie (niveau_id, serie_id) ON DELETE RESTRICT,
    CONSTRAINT decision_fin_annee_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('decision_fin_annee');
SELECT outil_proteger_annee('decision_fin_annee');
CREATE UNIQUE INDEX decision_fin_annee_unique ON decision_fin_annee (inscription_id) WHERE deleted_at IS NULL;

-- Une décision : inscription en cours ; redoublement au même niveau ; série du niveau suivant
-- s'il en a ; admis sans niveau seulement s'il n'y a pas de niveau suivant.
CREATE FUNCTION decision_fin_annee_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i inscription%ROWTYPE;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.statut <> 'inscrit' OR i.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'DECISION_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.decision = 'redouble' AND NEW.niveau_suivant_id <> i.niveau_id THEN
        RAISE EXCEPTION 'DECISION_INCOHERENTE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.niveau_suivant_id IS NOT NULL AND NEW.serie_suivante_id IS NULL
       AND EXISTS (SELECT 1 FROM niveau_serie WHERE niveau_id = NEW.niveau_suivant_id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'SERIE_REQUISE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.decision = 'admis' AND NEW.niveau_suivant_id IS NULL
       AND outil_niveau_suivant(i.niveau_id) IS NOT NULL THEN
        RAISE EXCEPTION 'NIVEAU_SUIVANT_REQUIS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Le niveau d'après : le suivant du cycle, sinon le premier du cycle suivant ; aucun après le
-- dernier niveau du dernier cycle.
CREATE FUNCTION outil_niveau_suivant(n uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT s.id
      FROM niveau x
      JOIN cycle cx ON cx.id = x.cycle_id
      JOIN niveau s ON s.deleted_at IS NULL AND s.actif
      JOIN cycle cs ON cs.id = s.cycle_id AND cs.deleted_at IS NULL AND cs.actif
     WHERE x.id = n
       AND ((s.cycle_id = x.cycle_id AND s.ordre > x.ordre) OR cs.ordre > cx.ordre)
     ORDER BY cs.ordre, s.ordre
     LIMIT 1
$$;

CREATE TRIGGER decision_fin_annee_controle BEFORE INSERT OR UPDATE ON decision_fin_annee
    FOR EACH ROW EXECUTE FUNCTION decision_fin_annee_controler();

-- Année clôturée : rien ne s'écrit, sauf une fusion d'élèves (S3) et le passage d'une décision
-- « en attente d'examen » à admis ou redouble (référence : seule exception, D34).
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
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'decision_fin_annee'
           AND to_jsonb(OLD) ->> 'decision' = 'en_attente_examen'
           AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'redouble')
           AND (to_jsonb(NEW) - decision) = (to_jsonb(OLD) - decision) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Clôture de l'année : chaque élève inscrit est dans une classe et a sa décision ; toutes les
-- périodes sont clôturées, aucune réouverture en cours (D97, D34). Le verrou de l'année pris
-- par la mise à jour attend les écritures en cours (elles la lisent verrouillée en partage).
CREATE FUNCTION annee_scolaire_controler_cloture() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.statut = 'cloturee' AND OLD.statut <> 'cloturee' THEN
        IF EXISTS (SELECT 1 FROM inscription WHERE annee_scolaire_id = NEW.id AND statut = 'inscrit'
                     AND classe_id IS NULL AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'INSCRIPTIONS_NON_REPARTIES' USING ERRCODE = 'P0001';
        END IF;
        IF EXISTS (SELECT 1 FROM calendrier_periode WHERE annee_scolaire_id = NEW.id
                     AND NOT cloturee AND deleted_at IS NULL)
           OR EXISTS (SELECT 1 FROM reouverture_periode WHERE annee_scolaire_id = NEW.id
                        AND fermee_le IS NULL AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'PERIODES_NON_CLOTUREES' USING ERRCODE = 'P0001';
        END IF;
        IF EXISTS (SELECT 1 FROM inscription i WHERE i.annee_scolaire_id = NEW.id
                     AND i.statut = 'inscrit' AND i.deleted_at IS NULL
                     AND NOT EXISTS (SELECT 1 FROM decision_fin_annee d
                                      WHERE d.inscription_id = i.id AND d.deleted_at IS NULL)) THEN
            RAISE EXCEPTION 'DECISIONS_MANQUANTES' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
-- Nommé pour passer après annee_scolaire_controle (ordre alphabétique) : un passage interdit
-- est refusé comme tel avant ces conditions.
CREATE TRIGGER annee_scolaire_verifier_cloture BEFORE UPDATE ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_controler_cloture();
