-- Propre au serveur d'école. Portée locale : ne circule jamais (comme compteur_sequence
-- dans la référence). DATA_MODEL.md § 5, D85, D86.
--
-- Le dernier numéro de matricule donné, par année d'entrée. Le numéro suivant est pris par
-- une seule instruction qui incrémente et renvoie le compteur : la ligne reste verrouillée
-- jusqu'à la fin de la transaction, deux inscriptions simultanées ne peuvent pas obtenir le
-- même numéro. L'unicité de matricule_ecole reste le dernier rempart.

CREATE TABLE compteur_matricule (
    ecole_id       uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    annee_code     text NOT NULL CONSTRAINT compteur_matricule_annee_code_non_vide CHECK (btrim(annee_code) <> ''),
    dernier_numero integer NOT NULL CONSTRAINT compteur_matricule_dernier_numero_positif
                       CHECK (dernier_numero > 0),
    PRIMARY KEY (ecole_id, annee_code)
);
