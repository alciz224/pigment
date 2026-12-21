-- Assiduité assouplie (D-030, validée par le porteur du projet le 2026-12-21 ;
-- DATA_MODEL.md § 10, « Assouplissements »). Écarts signalés à la référence : D58 (mode figé)
-- et D59 (appel de fin attendu).
--
-- 1. Le mode « début et fin de journée » devient « journée » : un appel par jour, un second
--    à la fin facultatif.
-- 2. Le mode change en cours d'année ; il vaut à partir du lendemain du dernier appel, les
--    jours déjà appelés gardent le leur.
-- 3. Plus de « journée à confirmer » : un appel unique est définitif.

ALTER TABLE annee_scolaire DROP CONSTRAINT annee_scolaire_mode_appel_valide;
UPDATE annee_scolaire SET mode_appel = 'journee' WHERE mode_appel = 'debut_fin_journee';
ALTER TABLE annee_scolaire ADD CONSTRAINT annee_scolaire_mode_appel_valide
    CHECK (mode_appel IN ('demi_journee', 'journee', 'cours'));
COMMENT ON COLUMN annee_scolaire.mode_appel IS
    'Mode d''appel du début de l''année ; les changements suivants sont dans changement_mode_appel';

DROP TRIGGER annee_scolaire_mode ON annee_scolaire;
DROP FUNCTION annee_scolaire_figer_mode();

ALTER TABLE absence DROP CONSTRAINT absence_confirmation_coherente;
ALTER TABLE absence DROP COLUMN journee_confirmee;

-- Changements du mode d'appel en cours d'année -----------------------------------------------
CREATE TABLE changement_mode_appel (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    -- Premier jour où le nouveau mode s'applique.
    depuis            date NOT NULL,
    mode_appel        text NOT NULL CONSTRAINT changement_mode_appel_mode_appel_valide
                          CHECK (mode_appel IN ('demi_journee', 'journee', 'cours')),
    CONSTRAINT changement_mode_appel_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('changement_mode_appel');
SELECT outil_proteger_annee('changement_mode_appel');
CREATE UNIQUE INDEX changement_mode_appel_depuis_unique ON changement_mode_appel (annee_scolaire_id, depuis)
    WHERE deleted_at IS NULL;

-- Le mode d'appel en vigueur un jour donné.
CREATE FUNCTION mode_appel_du(annee uuid, jour date) RETURNS text
LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT c.mode_appel FROM changement_mode_appel c
          WHERE c.annee_scolaire_id = annee AND c.depuis <= jour AND c.deleted_at IS NULL
          ORDER BY c.depuis DESC LIMIT 1),
        (SELECT a.mode_appel FROM annee_scolaire a WHERE a.id = annee))
$$;

CREATE OR REPLACE FUNCTION assiduite_controler_annee(annee uuid, jour date, demi text, attribution uuid)
RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    a annee_scolaire%ROWTYPE;
    mode text;
BEGIN
    -- En partage : un changement de mode attend cette écriture, ou elle l'attend.
    SELECT * INTO a FROM annee_scolaire WHERE id = annee FOR SHARE;
    IF jour < a.date_debut OR jour > a.date_fin THEN
        RAISE EXCEPTION 'ABSENCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    mode := mode_appel_du(annee, jour);
    IF (demi = 'journee') <> (mode = 'journee')
       OR (attribution IS NOT NULL) <> (mode = 'cours') THEN
        RAISE EXCEPTION 'MODE_APPEL_AUTRE' USING ERRCODE = 'P0001';
    END IF;
END;
$$;
