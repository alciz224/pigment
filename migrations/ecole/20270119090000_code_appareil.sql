-- B38 (D-097) : relier un poste ou un téléphone avec un code court, à usage unique, échangé
-- contre la clé de l'appareil (D-026, point 1). Le serveur n'en garde que l'empreinte. Un seul
-- code vaut à la fois par appareil : le suivant remplace le précédent.
CREATE TABLE code_appareil (
    appareil_id uuid PRIMARY KEY REFERENCES appareil (id) ON DELETE RESTRICT,
    empreinte   text NOT NULL
                    CONSTRAINT code_appareil_empreinte_valide CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    donne_le    timestamptz NOT NULL DEFAULT now(),
    expire_le   timestamptz NOT NULL,
    utilise_le  timestamptz,
    CONSTRAINT code_appareil_dates_coherentes CHECK (expire_le > donne_le)
);
CREATE UNIQUE INDEX code_appareil_empreinte_unique ON code_appareil (empreinte);
