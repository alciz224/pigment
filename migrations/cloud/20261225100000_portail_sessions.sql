-- Tranche T6 : sessions des portails au cloud et garde contre l'essai des mots de passe
-- (DATA_MODEL.md § 12 « Routes des portails » ; D-037). Tables locales : ne circulent jamais.

-- Une personne connectée à son portail (parent, élève). Le jeton n'est gardé qu'en empreinte.
CREATE TABLE session_portail (
    id             uuid PRIMARY KEY,
    utilisateur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    empreinte      text NOT NULL CONSTRAINT session_portail_empreinte_format CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    ouverte_le     timestamptz NOT NULL DEFAULT now(),
    expire_le      timestamptz NOT NULL,
    vue_le         timestamptz NOT NULL DEFAULT now(),
    fermee_le      timestamptz,
    CONSTRAINT session_portail_dates_coherentes CHECK (expire_le > ouverte_le)
);
SELECT outil_preparer_table('session_portail');
DROP TRIGGER session_portail_journal ON session_portail;
CREATE UNIQUE INDEX session_portail_empreinte_unique ON session_portail (empreinte);
CREATE INDEX session_portail_utilisateur ON session_portail (utilisateur_id) WHERE fermee_le IS NULL;

-- Chaque connexion tentée sur un identifiant : 5 échecs en 15 minutes ferment la porte.
CREATE TABLE tentative_connexion (
    id          uuid PRIMARY KEY,
    identifiant text NOT NULL CONSTRAINT tentative_connexion_identifiant_non_vide CHECK (btrim(identifiant) <> ''),
    reussie     boolean NOT NULL,
    le          timestamptz NOT NULL DEFAULT now()
);
SELECT outil_preparer_table('tentative_connexion');
DROP TRIGGER tentative_connexion_journal ON tentative_connexion;
CREATE INDEX tentative_connexion_identifiant ON tentative_connexion (identifiant, le);
