-- Routes du bureau (D-041) : la garde des essais de connexion au serveur d'école, comme au
-- portail (D-037) : cinq mots de passe faux en quinze minutes bloquent l'identifiant.
-- Table locale du serveur d'école.
CREATE TABLE tentative_session (
    id          uuid PRIMARY KEY,
    identifiant text NOT NULL CONSTRAINT tentative_session_identifiant_non_vide
                    CHECK (btrim(identifiant) <> ''),
    reussie     boolean NOT NULL,
    le          timestamptz NOT NULL DEFAULT now()
);
SELECT outil_preparer_table('tentative_session');
DROP TRIGGER tentative_session_journal ON tentative_session;
CREATE INDEX tentative_session_identifiant ON tentative_session (identifiant, le);
