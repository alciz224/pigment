-- Relance de la relecture de sécurité (D-055) : au cloud, l'école qui a fait naître une fiche
-- globale (élève, compte). Un fait que l'école ne peut pas fabriquer : il est noté par le cloud
-- à la réception, quand la fiche n'existait pas encore. Table locale : ne circule jamais.
-- Sans clé vers `ecole` : au premier paquet d'une école, son directeur arrive avant elle.
CREATE TABLE origine_fiche (
    id        uuid PRIMARY KEY,
    table_nom text NOT NULL CONSTRAINT origine_fiche_table_nom_valide
                  CHECK (table_nom IN ('eleve', 'utilisateur')),
    ligne_id  uuid NOT NULL,
    ecole_id  uuid NOT NULL
);
SELECT outil_preparer_table('origine_fiche');
CREATE UNIQUE INDEX origine_fiche_unique ON origine_fiche (table_nom, ligne_id)
    WHERE deleted_at IS NULL;
-- Locale : pas de journal (E-057).
DROP TRIGGER origine_fiche_journal ON origine_fiche;
