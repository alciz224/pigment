-- Tranche T3, sous-étape Y2 : la clé de liaison gardée par le serveur d'école (T15 ;
-- D-025, point 1). Une seule ligne ; ne circule jamais.
CREATE TABLE liaison_cloud (
    id        smallint PRIMARY KEY DEFAULT 1 CONSTRAINT liaison_cloud_ligne_unique CHECK (id = 1),
    adresse   text NOT NULL CONSTRAINT liaison_cloud_adresse_valide CHECK (adresse ~ '^https?://[^ ]+$'),
    cle       text NOT NULL CONSTRAINT liaison_cloud_cle_valide CHECK (cle ~ '^[0-9a-f]{64}$'),
    liee_le   timestamptz NOT NULL DEFAULT now(),
    -- Vide quand la liaison a été posée par une restauration (personne n'est encore connecté).
    liee_par  uuid REFERENCES utilisateur (id) ON DELETE RESTRICT
);
