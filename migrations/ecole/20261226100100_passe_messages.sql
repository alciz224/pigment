-- Tranche T6 P4b : la relecture des comptes de toute l'école n'a lieu qu'une fois par jour
-- (section 17, « Où naît le message »). Table locale du serveur d'école.
CREATE TABLE relecture_comptes (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    annee_scolaire_id uuid NOT NULL REFERENCES annee_scolaire (id) ON DELETE RESTRICT,
    relue_le          date NOT NULL
);
SELECT outil_preparer_table('relecture_comptes');
DROP TRIGGER relecture_comptes_journal ON relecture_comptes;
CREATE UNIQUE INDEX relecture_comptes_unique ON relecture_comptes (annee_scolaire_id);
