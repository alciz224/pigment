-- Référentiels nationaux (DATA_MODEL.md § 2). Écrits au cloud, copiés dans les écoles.
-- Reprend D05, D07, D08, D09, D47, D72, D73, D151, D164, D165.

-- Géographie (D07, D151) ----------------------------------------------------------
CREATE TABLE region (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT region_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('region');
SELECT outil_preparer_referentiel('region');
CREATE UNIQUE INDEX region_libelle_unique ON region (libelle) WHERE deleted_at IS NULL;

CREATE TABLE prefecture (
    id        uuid PRIMARY KEY,
    region_id uuid NOT NULL REFERENCES region (id) ON DELETE RESTRICT,
    libelle   text NOT NULL CONSTRAINT prefecture_libelle_non_vide CHECK (btrim(libelle) <> ''),
    type      text NOT NULL CONSTRAINT prefecture_type_valide CHECK (type IN ('prefecture', 'ville'))
);
SELECT outil_preparer_table('prefecture');
SELECT outil_preparer_referentiel('prefecture');
CREATE UNIQUE INDEX prefecture_libelle_unique ON prefecture (region_id, libelle) WHERE deleted_at IS NULL;

CREATE TABLE commune (
    id            uuid PRIMARY KEY,
    prefecture_id uuid NOT NULL REFERENCES prefecture (id) ON DELETE RESTRICT,
    libelle       text NOT NULL CONSTRAINT commune_libelle_non_vide CHECK (btrim(libelle) <> ''),
    type          text NOT NULL CONSTRAINT commune_type_valide CHECK (type IN ('urbaine', 'rurale'))
);
SELECT outil_preparer_table('commune');
SELECT outil_preparer_referentiel('commune');
CREATE UNIQUE INDEX commune_libelle_unique ON commune (prefecture_id, libelle) WHERE deleted_at IS NULL;

CREATE TABLE localite (
    id         uuid PRIMARY KEY,
    commune_id uuid NOT NULL REFERENCES commune (id) ON DELETE RESTRICT,
    libelle    text NOT NULL CONSTRAINT localite_libelle_non_vide CHECK (btrim(libelle) <> ''),
    type       text NOT NULL CONSTRAINT localite_type_valide CHECK (type IN ('quartier', 'district'))
);
SELECT outil_preparer_table('localite');
SELECT outil_preparer_referentiel('localite');
CREATE UNIQUE INDEX localite_libelle_unique ON localite (commune_id, libelle) WHERE deleted_at IS NULL;

-- Pédagogie (D08, D164, D165) -----------------------------------------------------
CREATE TABLE cycle (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT cycle_libelle_non_vide CHECK (btrim(libelle) <> ''),
    ordre   smallint NOT NULL CONSTRAINT cycle_ordre_positif CHECK (ordre > 0)
);
SELECT outil_preparer_table('cycle');
SELECT outil_preparer_referentiel('cycle');
CREATE UNIQUE INDEX cycle_ordre_unique ON cycle (ordre) WHERE deleted_at IS NULL;

CREATE TABLE niveau (
    id       uuid PRIMARY KEY,
    cycle_id uuid NOT NULL REFERENCES cycle (id) ON DELETE RESTRICT,
    libelle  text NOT NULL CONSTRAINT niveau_libelle_non_vide CHECK (btrim(libelle) <> ''),
    ordre    smallint NOT NULL CONSTRAINT niveau_ordre_positif CHECK (ordre > 0),
    CONSTRAINT niveau_id_cycle_unique UNIQUE (id, cycle_id)
);
SELECT outil_preparer_table('niveau');
SELECT outil_preparer_referentiel('niveau');
CREATE UNIQUE INDEX niveau_ordre_unique ON niveau (cycle_id, ordre) WHERE deleted_at IS NULL;

-- « Option » de la référence, renommée pour ne pas se confondre avec le type Option de Rust.
CREATE TABLE serie (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT serie_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('serie');
SELECT outil_preparer_referentiel('serie');

CREATE TABLE niveau_serie (
    id        uuid PRIMARY KEY,
    niveau_id uuid NOT NULL REFERENCES niveau (id) ON DELETE RESTRICT,
    serie_id  uuid NOT NULL REFERENCES serie (id) ON DELETE RESTRICT,
    -- Cible des clés composites (niveau_id, serie_id) des classes, programmes et inscriptions.
    CONSTRAINT niveau_serie_unique UNIQUE (niveau_id, serie_id)
);
SELECT outil_preparer_table('niveau_serie');

CREATE TABLE matiere (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT matiere_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('matiere');
SELECT outil_preparer_referentiel('matiere');

-- Temps (D09) --------------------------------------------------------------------
CREATE TABLE annee (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT annee_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('annee');
SELECT outil_preparer_referentiel('annee');
CREATE UNIQUE INDEX annee_libelle_unique ON annee (libelle) WHERE deleted_at IS NULL;

CREATE TABLE type_periode (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT type_periode_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('type_periode');
SELECT outil_preparer_referentiel('type_periode');

CREATE TABLE periode (
    id              uuid PRIMARY KEY,
    type_periode_id uuid NOT NULL REFERENCES type_periode (id) ON DELETE RESTRICT,
    libelle         text NOT NULL CONSTRAINT periode_libelle_non_vide CHECK (btrim(libelle) <> ''),
    ordre           smallint NOT NULL CONSTRAINT periode_ordre_positif CHECK (ordre > 0),
    CONSTRAINT periode_id_type_unique UNIQUE (id, type_periode_id)
);
SELECT outil_preparer_table('periode');
SELECT outil_preparer_referentiel('periode');
CREATE UNIQUE INDEX periode_ordre_unique ON periode (type_periode_id, ordre) WHERE deleted_at IS NULL;

-- Rôles et permissions (D47, D48, D72, D73) ---------------------------------------
CREATE TABLE role (
    id         uuid PRIMARY KEY,
    libelle    text NOT NULL CONSTRAINT role_libelle_non_vide CHECK (btrim(libelle) <> ''),
    portee     text NOT NULL CONSTRAINT role_portee_valide CHECK (portee IN ('plateforme', 'ecole')),
    portail    text NOT NULL CONSTRAINT role_portail_valide CHECK (portail IN
                   ('plateforme', 'administration', 'enseignant', 'comptabilite', 'parent', 'eleve')),
    mode_acces text NOT NULL CONSTRAINT role_mode_acces_valide CHECK (mode_acces IN
                   ('affectation', 'inscription', 'tutelle'))
);
SELECT outil_preparer_table('role');
SELECT outil_preparer_referentiel('role');

CREATE TABLE permission (
    id          uuid PRIMARY KEY,
    libelle     text NOT NULL CONSTRAINT permission_libelle_non_vide CHECK (btrim(libelle) <> ''),
    module      text NOT NULL CONSTRAINT permission_module_non_vide CHECK (btrim(module) <> ''),
    portee      text NOT NULL CONSTRAINT permission_portee_valide CHECK (portee IN ('plateforme', 'ecole')),
    verrouillee boolean NOT NULL DEFAULT false
);
SELECT outil_preparer_table('permission');
SELECT outil_preparer_referentiel('permission');
ALTER TABLE permission
    ADD CONSTRAINT permission_code_format CHECK (code ~ '^[a-z_]+\.[a-z_]+$');

CREATE TABLE role_permission (
    id            uuid PRIMARY KEY,
    role_id       uuid NOT NULL REFERENCES role (id) ON DELETE RESTRICT,
    permission_id uuid NOT NULL REFERENCES permission (id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('role_permission');
CREATE UNIQUE INDEX role_permission_unique ON role_permission (role_id, permission_id)
    WHERE deleted_at IS NULL;

-- Un rôle ne reçoit par défaut que des permissions de sa portée (référence § 10).
CREATE FUNCTION role_permission_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (SELECT portee FROM role WHERE id = NEW.role_id)
       <> (SELECT portee FROM permission WHERE id = NEW.permission_id) THEN
        RAISE EXCEPTION 'ROLE_PERMISSION_PORTEE_DIFFERENTE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER role_permission_verifier BEFORE INSERT OR UPDATE ON role_permission
    FOR EACH ROW EXECUTE FUNCTION role_permission_verifier();
