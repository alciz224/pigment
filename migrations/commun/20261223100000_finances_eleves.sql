-- Finances, sous-étape F2 (DATA_MODEL.md § 11 ; D62, D63, D64, D142 ; D-032 points 1 à 3) :
-- frais des élèves, échéancier de l'élève, réductions.

-- Cibles des clés composites : un frais porte l'élève et le type de frais de ce qu'il cite.
ALTER TABLE inscription
    ADD CONSTRAINT inscription_id_annee_eleve_unique UNIQUE (id, ecole_id, annee_scolaire_id, eleve_id);
ALTER TABLE tarif
    ADD CONSTRAINT tarif_id_type_unique UNIQUE (id, ecole_id, annee_scolaire_id, type_frais_id);

-- --- Frais dus (D63) -----------------------------------------------------------------------
CREATE TABLE frais_du (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    eleve_id          uuid NOT NULL,
    tarif_id          uuid NOT NULL,
    type_frais_id     uuid NOT NULL,
    montant_initial   bigint NOT NULL CONSTRAINT frais_du_montant_positif CHECK (montant_initial > 0),
    statut            text NOT NULL DEFAULT 'actif' CONSTRAINT frais_du_statut_valide
                          CHECK (statut IN ('actif', 'annule')),
    motif_annulation  text,
    annule_le         timestamptz,
    CONSTRAINT frais_du_annulation_coherente CHECK (
        (statut = 'annule') = (motif_annulation IS NOT NULL AND btrim(motif_annulation) <> '')
        AND (statut = 'annule') = (annule_le IS NOT NULL)),
    CONSTRAINT frais_du_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id, eleve_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id, eleve_id) ON DELETE RESTRICT,
    CONSTRAINT frais_du_tarif_fk FOREIGN KEY (tarif_id, ecole_id, annee_scolaire_id, type_frais_id)
        REFERENCES tarif (id, ecole_id, annee_scolaire_id, type_frais_id) ON DELETE RESTRICT,
    CONSTRAINT frais_du_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('frais_du');
SELECT outil_proteger_annee('frais_du');
-- Un changement de classe ne fait pas payer deux fois (chaîne de l'année, D63).
CREATE UNIQUE INDEX frais_du_actif_unique ON frais_du (ecole_id, eleve_id, annee_scolaire_id, type_frais_id)
    WHERE statut = 'actif' AND deleted_at IS NULL;
CREATE INDEX frais_du_inscription ON frais_du (inscription_id);
CREATE INDEX frais_du_tarif ON frais_du (tarif_id) WHERE statut = 'actif' AND deleted_at IS NULL;

-- Un frais naît sur une inscription en cours ; un frais annulé ne revient pas.
CREATE FUNCTION frais_du_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' AND NOT EXISTS (
           SELECT 1 FROM inscription i WHERE i.id = NEW.inscription_id AND i.statut = 'inscrit') THEN
        RAISE EXCEPTION 'INSCRIPTION_INACTIVE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND OLD.statut = 'annule' AND NEW.statut = 'actif' THEN
        RAISE EXCEPTION 'FRAIS_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.montant_initial <> OLD.montant_initial THEN
        RAISE EXCEPTION 'MONTANT_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER frais_du_controle BEFORE INSERT OR UPDATE ON frais_du
    FOR EACH ROW EXECUTE FUNCTION frais_du_controler();

-- Un tarif ne se retire pas sous un frais actif (D61).
CREATE FUNCTION tarif_garder_frais() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND EXISTS (
           SELECT 1 FROM frais_du f
            WHERE f.tarif_id = NEW.id AND f.statut = 'actif' AND f.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'TARIF_UTILISE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER tarif_frais BEFORE UPDATE OF deleted_at ON tarif
    FOR EACH ROW EXECUTE FUNCTION tarif_garder_frais();

-- --- Échéancier de l'élève (D62) -------------------------------------------------------------
CREATE TABLE echeance_eleve (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    frais_du_id       uuid NOT NULL,
    libelle           text NOT NULL CONSTRAINT echeance_eleve_libelle_non_vide CHECK (btrim(libelle) <> ''),
    date_limite       date NOT NULL,
    montant           bigint NOT NULL CONSTRAINT echeance_eleve_montant_positif CHECK (montant > 0),
    CONSTRAINT echeance_eleve_frais_fk FOREIGN KEY (frais_du_id, ecole_id, annee_scolaire_id)
        REFERENCES frais_du (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('echeance_eleve');
SELECT outil_proteger_annee('echeance_eleve');
CREATE UNIQUE INDEX echeance_eleve_date_unique ON echeance_eleve (frais_du_id, date_limite)
    WHERE deleted_at IS NULL;

CREATE FUNCTION echeance_eleve_controler() RETURNS trigger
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
CREATE TRIGGER echeance_eleve_controle BEFORE INSERT OR UPDATE ON echeance_eleve
    FOR EACH ROW EXECUTE FUNCTION echeance_eleve_controler();

CREATE FUNCTION annee_scolaire_garder_echeances_eleves() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM echeance_eleve e
                WHERE e.annee_scolaire_id = NEW.id AND e.deleted_at IS NULL
                  AND e.date_limite NOT BETWEEN NEW.date_debut AND NEW.date_fin) THEN
        RAISE EXCEPTION 'ECHEANCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER annee_scolaire_echeances_eleves AFTER UPDATE OF date_debut, date_fin ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_garder_echeances_eleves();

-- --- Réductions (D64, D142) ------------------------------------------------------------------
CREATE TABLE type_reduction (
    id            uuid PRIMARY KEY,
    ecole_id      uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    code          text NOT NULL CONSTRAINT type_reduction_code_format CHECK (code ~ '^[A-Z0-9_]{1,20}$'),
    libelle       text NOT NULL CONSTRAINT type_reduction_libelle_non_vide CHECK (btrim(libelle) <> ''),
    mode          text NOT NULL CONSTRAINT type_reduction_mode_valide CHECK (mode IN ('pourcentage', 'montant')),
    -- Pourcentage entier (1 à 100) ou montant en GNF.
    valeur_defaut bigint,
    actif         boolean NOT NULL DEFAULT true,
    CONSTRAINT type_reduction_valeur_valide CHECK (
        valeur_defaut IS NULL OR (valeur_defaut > 0 AND (mode = 'montant' OR valeur_defaut <= 100))),
    CONSTRAINT type_reduction_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('type_reduction');
CREATE UNIQUE INDEX type_reduction_code_unique ON type_reduction (ecole_id, code) WHERE deleted_at IS NULL;

CREATE TABLE reduction (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    frais_du_id       uuid NOT NULL,
    type_reduction_id uuid NOT NULL,
    mode              text NOT NULL CONSTRAINT reduction_mode_valide CHECK (mode IN ('pourcentage', 'montant')),
    valeur            bigint NOT NULL,
    -- Figé à l'octroi (pourcentage du montant initial, arrondi vers le bas).
    montant           bigint NOT NULL CONSTRAINT reduction_montant_positif CHECK (montant > 0),
    motif             text NOT NULL CONSTRAINT reduction_motif_non_vide CHECK (btrim(motif) <> ''),
    accordee_par      uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    statut            text NOT NULL DEFAULT 'active' CONSTRAINT reduction_statut_valide
                          CHECK (statut IN ('active', 'annulee')),
    motif_annulation  text,
    annulee_par       uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    annulee_le        timestamptz,
    CONSTRAINT reduction_valeur_valide CHECK (valeur > 0 AND (mode = 'montant' OR valeur <= 100)),
    CONSTRAINT reduction_annulation_coherente CHECK (
        (statut = 'annulee') = (motif_annulation IS NOT NULL AND btrim(motif_annulation) <> '')
        AND (statut = 'annulee') = (annulee_par IS NOT NULL)
        AND (statut = 'annulee') = (annulee_le IS NOT NULL)),
    CONSTRAINT reduction_frais_fk FOREIGN KEY (frais_du_id, ecole_id, annee_scolaire_id)
        REFERENCES frais_du (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT reduction_type_fk FOREIGN KEY (type_reduction_id, ecole_id)
        REFERENCES type_reduction (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('reduction');
SELECT outil_proteger_annee('reduction');
CREATE INDEX reduction_frais ON reduction (frais_du_id);

-- Une réduction annulée ne revient pas ; une réduction ne change pas de montant.
CREATE FUNCTION reduction_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' AND NOT EXISTS (
           SELECT 1 FROM frais_du f WHERE f.id = NEW.frais_du_id AND f.statut = 'actif') THEN
        RAISE EXCEPTION 'FRAIS_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND (OLD.statut = 'annulee' AND NEW.statut = 'active'
                             OR NEW.montant <> OLD.montant) THEN
        RAISE EXCEPTION 'REDUCTION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER reduction_controle BEFORE INSERT OR UPDATE ON reduction
    FOR EACH ROW EXECUTE FUNCTION reduction_controler();

-- --- Le compte d'un frais, vérifié en fin de transaction --------------------------------------
-- Pour un frais actif : réductions actives ≤ montant initial (D142 ; F3 y ajoutera les
-- paiements) ; échéances vivantes = montant initial − réductions, ou aucune (dû en une fois,
-- D-032 point 1).
CREATE FUNCTION frais_du_verifier(frais uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    f          frais_du%ROWTYPE;
    reductions bigint;
    somme      bigint;
BEGIN
    SELECT * INTO f FROM frais_du WHERE id = frais;
    IF f.statut <> 'actif' OR f.deleted_at IS NOT NULL THEN
        RETURN;
    END IF;
    SELECT coalesce(sum(r.montant), 0) INTO reductions FROM reduction r
     WHERE r.frais_du_id = frais AND r.statut = 'active' AND r.deleted_at IS NULL;
    IF reductions > f.montant_initial THEN
        RAISE EXCEPTION 'REDUCTION_TROP_ELEVEE' USING ERRCODE = 'P0001';
    END IF;
    SELECT sum(e.montant) INTO somme FROM echeance_eleve e
     WHERE e.frais_du_id = frais AND e.deleted_at IS NULL;
    IF somme IS NOT NULL AND somme <> f.montant_initial - reductions THEN
        RAISE EXCEPTION 'ECHEANCIER_INCOMPLET' USING ERRCODE = 'P0001';
    END IF;
END;
$$;
CREATE FUNCTION frais_du_verifier_compte() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM frais_du_verifier(NEW.id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER frais_du_compte AFTER INSERT OR UPDATE ON frais_du
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION frais_du_verifier_compte();
CREATE FUNCTION frais_du_verifier_compte_lie() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM frais_du_verifier(NEW.frais_du_id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER echeance_eleve_compte AFTER INSERT OR UPDATE ON echeance_eleve
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION frais_du_verifier_compte_lie();
CREATE CONSTRAINT TRIGGER reduction_compte AFTER INSERT OR UPDATE ON reduction
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION frais_du_verifier_compte_lie();
