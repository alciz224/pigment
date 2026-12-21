-- Tranche T6, sous-étape P1 : ce que seul le cloud garde des comptes des portails
-- (DATA_MODEL.md § 12 ; D84 ; SERVICES.md P1). Tables locales : ne circulent jamais.

-- La graine de signature de la plateforme (Ed25519). Une seule ligne.
CREATE TABLE cle_privee_plateforme (
    id            uuid PRIMARY KEY,
    graine        text NOT NULL CONSTRAINT cle_privee_plateforme_graine_format CHECK (graine ~ '^[0-9a-f]{64}$'),
    cle_publique  text NOT NULL CONSTRAINT cle_privee_plateforme_cle_publique_format CHECK (cle_publique ~ '^[0-9a-f]{64}$'),
    unique_ligne  boolean NOT NULL DEFAULT true CONSTRAINT cle_privee_plateforme_ligne_valide CHECK (unique_ligne)
);
SELECT outil_preparer_table('cle_privee_plateforme');
CREATE UNIQUE INDEX cle_privee_plateforme_unique ON cle_privee_plateforme (unique_ligne);

-- Un code envoyé par SMS ou e-mail : création d'un compte, ou mot de passe oublié.
CREATE TABLE code_verification (
    id             uuid PRIMARY KEY,
    but            text NOT NULL CONSTRAINT code_verification_but_valide CHECK (but IN ('creation', 'mot_de_passe')),
    -- Vide pour une création : le compte n'existe qu'après la vérification.
    utilisateur_id uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    canal          text NOT NULL CONSTRAINT code_verification_canal_valide CHECK (canal IN ('sms', 'email')),
    destination    text NOT NULL CONSTRAINT code_verification_destination_non_vide CHECK (btrim(destination) <> ''),
    code_hash      text NOT NULL,
    -- Création : nom, prénom, identifiant, empreinte du mot de passe.
    donnees        jsonb,
    expire_le      timestamptz NOT NULL,
    essais         integer NOT NULL DEFAULT 0 CONSTRAINT code_verification_essais_positif CHECK (essais >= 0),
    utilise_le     timestamptz,
    CONSTRAINT code_verification_but_coherent CHECK (
        (but = 'creation' AND utilisateur_id IS NULL AND donnees IS NOT NULL)
        OR (but = 'mot_de_passe' AND utilisateur_id IS NOT NULL))
);
SELECT outil_preparer_table('code_verification');
CREATE INDEX code_verification_destination ON code_verification (destination, created_at);

-- Le code court de liaison d'un compte : son empreinte seule.
CREATE TABLE code_liaison (
    id             uuid PRIMARY KEY,
    utilisateur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    empreinte      text NOT NULL CONSTRAINT code_liaison_empreinte_valide CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    expire_le      timestamptz NOT NULL,
    utilise_le     timestamptz
);
SELECT outil_preparer_table('code_liaison');
CREATE UNIQUE INDEX code_liaison_empreinte_unique ON code_liaison (empreinte) WHERE deleted_at IS NULL;
CREATE INDEX code_liaison_utilisateur ON code_liaison (utilisateur_id) WHERE deleted_at IS NULL;

-- Tables locales : hors du journal (E-057).
DROP TRIGGER cle_privee_plateforme_journal ON cle_privee_plateforme;
DROP TRIGGER code_verification_journal ON code_verification;
DROP TRIGGER code_liaison_journal ON code_liaison;
