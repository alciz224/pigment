-- Finances, sous-étape F1 (DATA_MODEL.md § 11 ; D60 à D62, D65, D67 ; D-032) : modes de
-- paiement, types de frais, tarifs et échéanciers.

-- --- Modes de paiement (D65) ---------------------------------------------------------------
CREATE TABLE mode_paiement (
    id                    uuid PRIMARY KEY,
    libelle               text NOT NULL CONSTRAINT mode_paiement_libelle_non_vide CHECK (btrim(libelle) <> ''),
    reference_obligatoire boolean NOT NULL DEFAULT false
);
SELECT outil_preparer_table('mode_paiement');
SELECT outil_preparer_referentiel('mode_paiement');

-- Les modes que l'école accepte à sa caisse. Un mode retiré est marqué retiré : les reçus
-- déjà faits avec lui restent lisibles.
CREATE TABLE ecole_mode_paiement (
    id               uuid PRIMARY KEY,
    ecole_id         uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    mode_paiement_id uuid NOT NULL REFERENCES mode_paiement (id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('ecole_mode_paiement');
CREATE UNIQUE INDEX ecole_mode_paiement_unique ON ecole_mode_paiement (ecole_id, mode_paiement_id)
    WHERE deleted_at IS NULL;

-- --- Types de frais (D60) ------------------------------------------------------------------
CREATE TABLE type_frais (
    id          uuid PRIMARY KEY,
    ecole_id    uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    code        text NOT NULL CONSTRAINT type_frais_code_format CHECK (code ~ '^[A-Z0-9_]{1,20}$'),
    libelle     text NOT NULL CONSTRAINT type_frais_libelle_non_vide CHECK (btrim(libelle) <> ''),
    categorie   text NOT NULL CONSTRAINT type_frais_categorie_valide CHECK (categorie IN (
                    'scolarite', 'inscription', 'reinscription', 'examen', 'tenue', 'cantine',
                    'transport', 'fournitures', 'activite', 'autre')),
    obligatoire boolean NOT NULL DEFAULT true,
    actif       boolean NOT NULL DEFAULT true,
    CONSTRAINT type_frais_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('type_frais');
CREATE UNIQUE INDEX type_frais_code_unique ON type_frais (ecole_id, code) WHERE deleted_at IS NULL;

-- --- Tarifs (D61) ----------------------------------------------------------------------------
-- Portée : toute l'école (cycle et niveau vides), un cycle, ou un niveau (le cycle s'en déduit
-- et reste vide).
CREATE TABLE tarif (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    type_frais_id     uuid NOT NULL,
    cycle_id          uuid REFERENCES cycle (id) ON DELETE RESTRICT,
    niveau_id         uuid REFERENCES niveau (id) ON DELETE RESTRICT,
    montant           bigint NOT NULL CONSTRAINT tarif_montant_positif CHECK (montant > 0),
    CONSTRAINT tarif_portee_simple CHECK (cycle_id IS NULL OR niveau_id IS NULL),
    CONSTRAINT tarif_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT tarif_type_frais_fk FOREIGN KEY (type_frais_id, ecole_id)
        REFERENCES type_frais (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT tarif_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('tarif');
SELECT outil_proteger_annee('tarif');
CREATE UNIQUE INDEX tarif_portee_unique ON tarif (
    annee_scolaire_id, type_frais_id,
    coalesce(cycle_id, '00000000-0000-0000-0000-000000000000'),
    coalesce(niveau_id, '00000000-0000-0000-0000-000000000000'))
    WHERE deleted_at IS NULL;

CREATE FUNCTION tarif_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    cycle uuid;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    cycle := coalesce(NEW.cycle_id, (SELECT n.cycle_id FROM niveau n WHERE n.id = NEW.niveau_id));
    IF cycle IS NOT NULL AND NOT EXISTS (
           SELECT 1 FROM ecole_cycle e
            WHERE e.ecole_id = NEW.ecole_id AND e.cycle_id = cycle AND e.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'CYCLE_NON_OFFERT' USING ERRCODE = 'P0001';
    END IF;
    IF (TG_OP = 'INSERT' OR OLD.deleted_at IS NOT NULL) AND NOT (
           SELECT t.actif FROM type_frais t WHERE t.id = NEW.type_frais_id) THEN
        RAISE EXCEPTION 'TYPE_FRAIS_INACTIF' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER tarif_controle BEFORE INSERT OR UPDATE ON tarif
    FOR EACH ROW EXECUTE FUNCTION tarif_controler();

-- --- Échéanciers (D62) -----------------------------------------------------------------------
CREATE TABLE echeance_tarif (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    tarif_id          uuid NOT NULL,
    libelle           text NOT NULL CONSTRAINT echeance_tarif_libelle_non_vide CHECK (btrim(libelle) <> ''),
    date_limite       date NOT NULL,
    montant           bigint NOT NULL CONSTRAINT echeance_tarif_montant_positif CHECK (montant > 0),
    CONSTRAINT echeance_tarif_tarif_fk FOREIGN KEY (tarif_id, ecole_id, annee_scolaire_id)
        REFERENCES tarif (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('echeance_tarif');
SELECT outil_proteger_annee('echeance_tarif');
CREATE UNIQUE INDEX echeance_tarif_date_unique ON echeance_tarif (tarif_id, date_limite)
    WHERE deleted_at IS NULL;

CREATE FUNCTION echeance_tarif_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NOT EXISTS (
           SELECT 1 FROM annee_scolaire a
            WHERE a.id = NEW.annee_scolaire_id AND NEW.date_limite BETWEEN a.date_debut AND a.date_fin) THEN
        RAISE EXCEPTION 'ECHEANCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER echeance_tarif_controle BEFORE INSERT OR UPDATE ON echeance_tarif
    FOR EACH ROW EXECUTE FUNCTION echeance_tarif_controler();

-- La somme des échéances vivantes fait le montant du tarif, vérifiée en fin de transaction
-- (un échéancier se remplace en plusieurs écritures). Aucun échéancier est permis (D-032
-- point 1 : le tarif est alors dû en une fois, et signalé).
CREATE FUNCTION echeancier_verifier(tarif uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    attendu bigint;
    somme   bigint;
BEGIN
    SELECT t.montant INTO attendu FROM tarif t WHERE t.id = tarif AND t.deleted_at IS NULL;
    IF attendu IS NULL THEN
        IF EXISTS (SELECT 1 FROM echeance_tarif e WHERE e.tarif_id = tarif AND e.deleted_at IS NULL) THEN
            RAISE EXCEPTION 'ECHEANCIER_INCOMPLET' USING ERRCODE = 'P0001';
        END IF;
        RETURN;
    END IF;
    SELECT sum(e.montant) INTO somme FROM echeance_tarif e WHERE e.tarif_id = tarif AND e.deleted_at IS NULL;
    IF somme IS NOT NULL AND somme <> attendu THEN
        RAISE EXCEPTION 'ECHEANCIER_INCOMPLET' USING ERRCODE = 'P0001';
    END IF;
END;
$$;
CREATE FUNCTION echeance_tarif_verifier_somme() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM echeancier_verifier(NEW.tarif_id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER echeance_tarif_somme AFTER INSERT OR UPDATE ON echeance_tarif
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION echeance_tarif_verifier_somme();
CREATE FUNCTION tarif_verifier_somme() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM echeancier_verifier(NEW.id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER tarif_somme AFTER UPDATE ON tarif
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION tarif_verifier_somme();

-- Les dates d'une année ne laissent aucune échéance dehors (comme ses périodes).
CREATE FUNCTION annee_scolaire_garder_echeances() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM echeance_tarif e
                WHERE e.annee_scolaire_id = NEW.id AND e.deleted_at IS NULL
                  AND e.date_limite NOT BETWEEN NEW.date_debut AND NEW.date_fin) THEN
        RAISE EXCEPTION 'ECHEANCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER annee_scolaire_echeances AFTER UPDATE OF date_debut, date_fin ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_garder_echeances();
