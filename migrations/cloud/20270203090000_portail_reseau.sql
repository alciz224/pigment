-- D-118 : depuis un même réseau, ni codes sans fin (chaque SMS se paie), ni mots de passe essayés
-- sur beaucoup de comptes (DATA_MODEL.md § 12 « Routes des portails » ; D-114, point 11). Tables
-- locales : ne circulent jamais. `reseau` est l'adresse Internet de qui demande (les 64 premiers
-- bits en IPv6) : le ménage l'efface après un jour.

ALTER TABLE tentative_connexion ADD COLUMN reseau text
    CONSTRAINT tentative_connexion_reseau_non_vide CHECK (btrim(reseau) <> '');
CREATE INDEX tentative_connexion_reseau ON tentative_connexion (reseau, le)
    WHERE reseau IS NOT NULL AND NOT reussie;

-- Chaque code demandé, que le compte existe ou non : la réponse est alors la même (D79).
CREATE TABLE demande_de_code (
    id          uuid PRIMARY KEY,
    but         text NOT NULL CONSTRAINT demande_de_code_but_valide CHECK (but IN ('creation', 'mot_de_passe')),
    identifiant text NOT NULL CONSTRAINT demande_de_code_identifiant_non_vide CHECK (btrim(identifiant) <> ''),
    reseau      text CONSTRAINT demande_de_code_reseau_non_vide CHECK (btrim(reseau) <> ''),
    le          timestamptz NOT NULL DEFAULT now()
);
SELECT outil_preparer_table('demande_de_code');
DROP TRIGGER demande_de_code_journal ON demande_de_code;
CREATE INDEX demande_de_code_identifiant ON demande_de_code (identifiant, le) WHERE deleted_at IS NULL;
CREATE INDEX demande_de_code_reseau ON demande_de_code (reseau, le) WHERE reseau IS NOT NULL;
