-- Propre au serveur d'école. Portée locale : ne circule jamais.
-- L'identité de l'installation : quelle école ce serveur pilote, et sous quel appareil.
-- C'est d'ici que vient l'ecole_id de chaque écriture (ARCHITECTURE.md § 2), jamais d'une requête.

CREATE TABLE installation (
    -- Une seule ligne par serveur d'école.
    id          smallint PRIMARY KEY DEFAULT 1 CONSTRAINT installation_ligne_unique CHECK (id = 1),
    ecole_id    uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    appareil_id uuid NOT NULL,
    installe_le timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT installation_appareil_fk FOREIGN KEY (appareil_id, ecole_id)
        REFERENCES appareil (id, ecole_id) ON DELETE RESTRICT
);
