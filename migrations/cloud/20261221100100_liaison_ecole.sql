-- Tranche T3, sous-étape Y2 : la liaison d'une école avec le cloud (T15 ; D-025, point 1).
-- Propre au cloud, ne circule jamais.

-- Une clé remise à une école. Seule son empreinte SHA-256 est gardée.
CREATE TABLE liaison_ecole (
    id                   uuid PRIMARY KEY,
    nom_declare          text NOT NULL CONSTRAINT liaison_ecole_nom_declare_non_vide CHECK (btrim(nom_declare) <> ''),
    empreinte_cle        text NOT NULL CONSTRAINT liaison_ecole_empreinte_cle_valide CHECK (empreinte_cle ~ '^[0-9a-f]{64}$'),
    -- Fixée au premier dépôt ; la clé ne vaut ensuite que pour cette école.
    ecole_id             uuid,
    actif                boolean NOT NULL DEFAULT true,
    revoquee_le          timestamptz,
    derniere_utilisation timestamptz,
    CONSTRAINT liaison_ecole_revocation_coherente CHECK (actif = (revoquee_le IS NULL))
);
SELECT outil_preparer_table('liaison_ecole');
CREATE UNIQUE INDEX liaison_ecole_empreinte_unique ON liaison_ecole (empreinte_cle);
-- Une seule clé en service par école : la nouvelle remplace l'ancienne, révoquée.
CREATE UNIQUE INDEX liaison_ecole_ecole_active_unique ON liaison_ecole (ecole_id)
    WHERE actif AND ecole_id IS NOT NULL AND deleted_at IS NULL;

-- Un jeton court contre la clé : une heure. Empreinte seule.
CREATE TABLE jeton_liaison (
    id          uuid PRIMARY KEY,
    liaison_id  uuid NOT NULL REFERENCES liaison_ecole (id) ON DELETE RESTRICT,
    empreinte   text NOT NULL CONSTRAINT jeton_liaison_empreinte_valide CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    expire_le   timestamptz NOT NULL
);
SELECT outil_preparer_table('jeton_liaison');
CREATE UNIQUE INDEX jeton_liaison_empreinte_unique ON jeton_liaison (empreinte);

-- Tables locales : hors du journal (E-057).
DROP TRIGGER liaison_ecole_journal ON liaison_ecole;
DROP TRIGGER jeton_liaison_journal ON jeton_liaison;
