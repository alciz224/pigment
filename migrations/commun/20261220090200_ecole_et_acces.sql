-- Identité, école et droits (DATA_MODEL.md § 3). Tranche T0.
-- Reprend D10, D35, D45, D47, D76, D81, D82, D83, D89, D145, D148, D152, D162, D163, D166, D173.
-- ecole_id est porté par chaque table d'école et protégé par des clés composites
-- (D-010) ; il reste interne et n'est jamais montré dans les interfaces de l'école.

-- Comptes (globale) --------------------------------------------------------------
CREATE TABLE utilisateur (
    id                   uuid PRIMARY KEY,
    nom                  text NOT NULL CONSTRAINT utilisateur_nom_non_vide CHECK (btrim(nom) <> ''),
    prenom               text NOT NULL CONSTRAINT utilisateur_prenom_non_vide CHECK (btrim(prenom) <> ''),
    identifiant          citext NOT NULL CONSTRAINT utilisateur_identifiant_non_vide CHECK (btrim(identifiant) <> ''),
    telephone            text CONSTRAINT utilisateur_telephone_format CHECK (telephone ~ '^\+224[0-9]{9}$'),
    telephone_verifie    boolean NOT NULL DEFAULT false,
    email                citext CONSTRAINT utilisateur_email_format CHECK (email ~ '^[^@\s]+@[^@\s]+\.[^@\s]+$'),
    email_verifie        boolean NOT NULL DEFAULT false,
    mot_de_passe_hash    text,
    code_activation_hash text,
    actif                boolean NOT NULL DEFAULT true,
    -- Un compte a toujours un moyen d'être ouvert.
    CONSTRAINT utilisateur_moyen_ouverture CHECK
        (mot_de_passe_hash IS NOT NULL OR code_activation_hash IS NOT NULL),
    CONSTRAINT utilisateur_telephone_verifie_renseigne CHECK
        (NOT telephone_verifie OR telephone IS NOT NULL),
    CONSTRAINT utilisateur_email_verifie_renseigne CHECK
        (NOT email_verifie OR email IS NOT NULL)
);
SELECT outil_preparer_table('utilisateur');
CREATE UNIQUE INDEX utilisateur_identifiant_unique ON utilisateur (identifiant) WHERE deleted_at IS NULL;
-- D76 : un numéro de téléphone pour un seul compte.
CREATE UNIQUE INDEX utilisateur_telephone_unique ON utilisateur (telephone)
    WHERE telephone IS NOT NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX utilisateur_email_unique ON utilisateur (email)
    WHERE email IS NOT NULL AND deleted_at IS NULL;

-- École --------------------------------------------------------------------------
CREATE TABLE ecole (
    id                uuid PRIMARY KEY,
    -- Facultative tant que le référentiel est incomplet (D166).
    localite_id       uuid REFERENCES localite (id) ON DELETE RESTRICT,
    code_officiel     text CONSTRAINT ecole_code_officiel_non_vide CHECK (btrim(code_officiel) <> ''),
    nom               text NOT NULL CONSTRAINT ecole_nom_non_vide CHECK (btrim(nom) <> ''),
    statut_juridique  text NOT NULL CONSTRAINT ecole_statut_juridique_valide CHECK (statut_juridique IN ('public', 'prive')),
    -- Une école propose soit le général, soit le franco-arabe, jamais les deux (D163).
    type_enseignement text NOT NULL CONSTRAINT ecole_type_enseignement_valide CHECK (type_enseignement IN ('general', 'franco_arabe')),
    actif             boolean NOT NULL DEFAULT true
);
SELECT outil_preparer_table('ecole');
CREATE UNIQUE INDEX ecole_code_officiel_unique ON ecole (code_officiel)
    WHERE code_officiel IS NOT NULL AND deleted_at IS NULL;

-- Appareils (D89, D148, D173) ----------------------------------------------------
CREATE TABLE appareil (
    id            uuid PRIMARY KEY,
    ecole_id      uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    nom           text NOT NULL CONSTRAINT appareil_nom_non_vide CHECK (btrim(nom) <> ''),
    -- Court, en majuscules et chiffres (ex. T03) [HYPOTHÈSE sur le format].
    code          text NOT NULL CONSTRAINT appareil_code_format CHECK (code ~ '^[A-Z0-9]{1,8}$'),
    type          text NOT NULL CONSTRAINT appareil_type_valide CHECK (type IN ('serveur_ecole', 'poste', 'mobile')),
    derniere_sync timestamptz,
    actif         boolean NOT NULL DEFAULT true,
    -- D148 : un code d'appareil n'est jamais réutilisé, même après révocation ou
    -- suppression, car il entre dans les numéros de reçus. Unique sans condition.
    CONSTRAINT appareil_code_jamais_reutilise UNIQUE (ecole_id, code),
    CONSTRAINT appareil_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('appareil');
CREATE UNIQUE INDEX appareil_nom_unique ON appareil (ecole_id, lower(nom)) WHERE deleted_at IS NULL;
-- Un seul serveur d'école actif par école.
CREATE UNIQUE INDEX appareil_un_serveur_actif ON appareil (ecole_id)
    WHERE type = 'serveur_ecole' AND actif AND deleted_at IS NULL;

-- Les tables créées avant appareil et utilisateur reçoivent maintenant leurs clés d'auteur.
SELECT outil_lier_auteurs();

CREATE TABLE ecole_cycle (
    id       uuid PRIMARY KEY,
    ecole_id uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    cycle_id uuid NOT NULL REFERENCES cycle (id) ON DELETE RESTRICT,
    -- Cible de la clé composite des calendriers. Un cycle retiré puis repris est
    -- réactivé (deleted_at vidé), pas recréé.
    CONSTRAINT ecole_cycle_unique UNIQUE (ecole_id, cycle_id)
);
SELECT outil_preparer_table('ecole_cycle');

CREATE TABLE salle (
    id          uuid PRIMARY KEY,
    ecole_id    uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    nom         text NOT NULL CONSTRAINT salle_nom_non_vide CHECK (btrim(nom) <> ''),
    capacite    smallint CONSTRAINT salle_capacite_positive CHECK (capacite > 0),
    type        text NOT NULL DEFAULT 'ordinaire' CONSTRAINT salle_type_valide CHECK (type IN
                    ('ordinaire', 'informatique', 'laboratoire', 'sport', 'bibliotheque', 'autre')),
    partageable boolean NOT NULL DEFAULT false,
    CONSTRAINT salle_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('salle');
CREATE UNIQUE INDEX salle_nom_unique ON salle (ecole_id, lower(nom)) WHERE deleted_at IS NULL;

CREATE TABLE enseignant (
    id             uuid PRIMARY KEY,
    ecole_id       uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    -- Facultatif : tous les enseignants n'ont pas de compte (D10, D152).
    utilisateur_id uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    matricule      text NOT NULL CONSTRAINT enseignant_matricule_non_vide CHECK (btrim(matricule) <> ''),
    nom            text NOT NULL CONSTRAINT enseignant_nom_non_vide CHECK (btrim(nom) <> ''),
    prenom         text NOT NULL CONSTRAINT enseignant_prenom_non_vide CHECK (btrim(prenom) <> ''),
    sexe           text NOT NULL CONSTRAINT enseignant_sexe_valide CHECK (sexe IN ('M', 'F')),
    telephone      text CONSTRAINT enseignant_telephone_format CHECK (telephone ~ '^\+224[0-9]{9}$'),
    actif          boolean NOT NULL DEFAULT true,
    CONSTRAINT enseignant_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('enseignant');
CREATE UNIQUE INDEX enseignant_matricule_unique ON enseignant (ecole_id, matricule) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX enseignant_utilisateur_unique ON enseignant (ecole_id, utilisateur_id)
    WHERE utilisateur_id IS NOT NULL AND deleted_at IS NULL;

-- Droits (D47, D81, D82, D83, D145) -----------------------------------------------
CREATE TABLE fonction (
    id       uuid PRIMARY KEY,
    ecole_id uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    code     text NOT NULL CONSTRAINT fonction_code_non_vide CHECK (btrim(code) <> ''),
    libelle  text NOT NULL CONSTRAINT fonction_libelle_non_vide CHECK (btrim(libelle) <> ''),
    portail  text NOT NULL CONSTRAINT fonction_portail_valide CHECK (portail IN ('administration', 'enseignant', 'comptabilite')),
    actif    boolean NOT NULL DEFAULT true,
    CONSTRAINT fonction_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('fonction');
CREATE UNIQUE INDEX fonction_code_unique ON fonction (ecole_id, code) WHERE deleted_at IS NULL;

CREATE TABLE fonction_permission (
    id            uuid PRIMARY KEY,
    ecole_id      uuid NOT NULL,
    fonction_id   uuid NOT NULL,
    permission_id uuid NOT NULL REFERENCES permission (id) ON DELETE RESTRICT,
    CONSTRAINT fonction_permission_fonction_fk FOREIGN KEY (fonction_id, ecole_id)
        REFERENCES fonction (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('fonction_permission');
CREATE UNIQUE INDEX fonction_permission_unique ON fonction_permission (fonction_id, permission_id)
    WHERE deleted_at IS NULL;

CREATE TABLE affectation (
    id             uuid PRIMARY KEY,
    utilisateur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    -- Vide pour une affectation de plateforme (gérée au cloud seulement).
    ecole_id       uuid REFERENCES ecole (id) ON DELETE RESTRICT,
    role_id        uuid REFERENCES role (id) ON DELETE RESTRICT,
    fonction_id    uuid,
    date_debut     date NOT NULL,
    date_fin       date,
    actif          boolean NOT NULL DEFAULT true,
    CONSTRAINT affectation_role_ou_fonction CHECK (num_nonnulls(role_id, fonction_id) = 1),
    CONSTRAINT affectation_dates_ordonnees CHECK (date_fin IS NULL OR date_fin > date_debut),
    CONSTRAINT affectation_fonction_avec_ecole CHECK (fonction_id IS NULL OR ecole_id IS NOT NULL),
    CONSTRAINT affectation_fonction_fk FOREIGN KEY (fonction_id, ecole_id)
        REFERENCES fonction (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('affectation');
CREATE UNIQUE INDEX affectation_unique ON affectation (utilisateur_id, ecole_id, role_id, fonction_id)
    NULLS NOT DISTINCT WHERE deleted_at IS NULL;

CREATE TABLE ajustement_permission (
    id            uuid PRIMARY KEY,
    ecole_id      uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    role_id       uuid NOT NULL REFERENCES role (id) ON DELETE RESTRICT,
    permission_id uuid NOT NULL REFERENCES permission (id) ON DELETE RESTRICT,
    accordee      boolean NOT NULL
);
SELECT outil_preparer_table('ajustement_permission');
CREATE UNIQUE INDEX ajustement_permission_unique ON ajustement_permission (ecole_id, role_id, permission_id)
    WHERE deleted_at IS NULL;

CREATE TABLE historique_droit (
    id        uuid PRIMARY KEY,
    ecole_id  uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    table_nom text NOT NULL CONSTRAINT historique_droit_table_valide CHECK (table_nom IN
                  ('affectation', 'ajustement_permission', 'fonction', 'fonction_permission')),
    ligne_id  uuid NOT NULL,
    action    text NOT NULL CONSTRAINT historique_droit_action_valide CHECK (action IN
                  ('creation', 'modification', 'suppression')),
    avant     jsonb,
    apres     jsonb,
    auteur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    date      timestamptz NOT NULL DEFAULT now()
);
SELECT outil_preparer_table('historique_droit');
-- D81 : jamais modifié ni supprimé.
CREATE TRIGGER historique_droit_immuable BEFORE UPDATE OR DELETE ON historique_droit
    FOR EACH ROW EXECUTE FUNCTION outil_interdire_modification();

-- Règles qui lisent d'autres tables ------------------------------------------------

-- D145 : un rôle de parent ou d'élève ne s'affecte jamais ; un rôle d'école exige une école.
CREATE FUNCTION affectation_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    r role%ROWTYPE;
BEGIN
    IF NEW.role_id IS NOT NULL THEN
        SELECT * INTO r FROM role WHERE id = NEW.role_id;
        IF r.mode_acces <> 'affectation' THEN
            RAISE EXCEPTION 'AFFECTATION_ROLE_NON_AFFECTABLE' USING ERRCODE = 'P0001';
        END IF;
        IF (r.portee = 'ecole') <> (NEW.ecole_id IS NOT NULL) THEN
            RAISE EXCEPTION 'AFFECTATION_PORTEE_ECOLE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER affectation_verifier BEFORE INSERT OR UPDATE ON affectation
    FOR EACH ROW EXECUTE FUNCTION affectation_verifier();

-- D83 : une fonction d'école ne reçoit que des permissions d'école non verrouillées.
CREATE FUNCTION fonction_permission_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    p permission%ROWTYPE;
BEGIN
    SELECT * INTO p FROM permission WHERE id = NEW.permission_id;
    IF p.portee <> 'ecole' OR p.verrouillee THEN
        RAISE EXCEPTION 'PERMISSION_NON_ATTRIBUABLE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER fonction_permission_verifier BEFORE INSERT OR UPDATE ON fonction_permission
    FOR EACH ROW EXECUTE FUNCTION fonction_permission_verifier();

-- D47 : on n'ajuste ni le directeur, ni une permission verrouillée, ni la plateforme.
CREATE FUNCTION ajustement_permission_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    r role%ROWTYPE;
    p permission%ROWTYPE;
BEGIN
    SELECT * INTO r FROM role WHERE id = NEW.role_id;
    SELECT * INTO p FROM permission WHERE id = NEW.permission_id;
    IF r.portee <> 'ecole' OR r.code = 'directeur' THEN
        RAISE EXCEPTION 'AJUSTEMENT_ROLE_INTERDIT' USING ERRCODE = 'P0001';
    END IF;
    IF p.portee <> 'ecole' OR p.verrouillee THEN
        RAISE EXCEPTION 'PERMISSION_NON_ATTRIBUABLE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER ajustement_permission_verifier BEFORE INSERT OR UPDATE ON ajustement_permission
    FOR EACH ROW EXECUTE FUNCTION ajustement_permission_verifier();
