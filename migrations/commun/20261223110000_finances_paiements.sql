-- Finances, sous-étape F3 (DATA_MODEL.md § 11 ; D65, D66, D69, D70, D148, D150, D161 ;
-- D-032 point 5 : au bureau seulement) : paiements, lignes, arrêtés de caisse.

-- --- Arrêtés de caisse (D69, D150) -------------------------------------------------------------
CREATE TABLE arrete_caisse (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    utilisateur_id    uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    jour              date NOT NULL,
    -- Totaux figés au moment de l'arrêté : espèces attendues = espèces reçues − espèces
    -- rendues (annulations de paiements déjà arrêtés).
    especes_recues    bigint NOT NULL CONSTRAINT arrete_caisse_especes_recues_positif CHECK (especes_recues >= 0),
    especes_rendues   bigint NOT NULL CONSTRAINT arrete_caisse_especes_rendues_positif CHECK (especes_rendues >= 0),
    autres_modes      bigint NOT NULL CONSTRAINT arrete_caisse_autres_modes_positif CHECK (autres_modes >= 0),
    paiements         integer NOT NULL CONSTRAINT arrete_caisse_paiements_positif CHECK (paiements >= 0),
    retardataires     integer NOT NULL CONSTRAINT arrete_caisse_retardataires_positif CHECK (retardataires >= 0),
    especes_comptees  bigint NOT NULL CONSTRAINT arrete_caisse_especes_comptees_positif CHECK (especes_comptees >= 0),
    ecart             bigint NOT NULL,
    commentaire       text,
    statut            text NOT NULL DEFAULT 'brouillon' CONSTRAINT arrete_caisse_statut_valide
                          CHECK (statut IN ('brouillon', 'valide')),
    valide_par        uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    valide_le         timestamptz,
    CONSTRAINT arrete_caisse_ecart_calcule CHECK (ecart = especes_comptees - (especes_recues - especes_rendues)),
    CONSTRAINT arrete_caisse_ecart_commente CHECK (
        ecart = 0 OR (commentaire IS NOT NULL AND btrim(commentaire) <> '')),
    CONSTRAINT arrete_caisse_validation_coherente CHECK (
        (statut = 'valide') = (valide_par IS NOT NULL) AND (statut = 'valide') = (valide_le IS NOT NULL)),
    CONSTRAINT arrete_caisse_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT arrete_caisse_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('arrete_caisse');
SELECT outil_proteger_annee('arrete_caisse');
-- D150 : par année (donc par école), utilisateur et jour.
CREATE UNIQUE INDEX arrete_caisse_jour_unique ON arrete_caisse (annee_scolaire_id, utilisateur_id, jour)
    WHERE deleted_at IS NULL;

CREATE FUNCTION arrete_caisse_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.statut = 'valide' THEN
        RAISE EXCEPTION 'ARRETE_VALIDE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER arrete_caisse_controle BEFORE UPDATE ON arrete_caisse
    FOR EACH ROW EXECUTE FUNCTION arrete_caisse_controler();

-- --- Paiements (D66, D70, D148) -----------------------------------------------------------------
CREATE TABLE paiement (
    id                   uuid PRIMARY KEY,
    ecole_id             uuid NOT NULL,
    annee_scolaire_id    uuid NOT NULL,
    numero_recu          text NOT NULL CONSTRAINT paiement_numero_recu_non_vide CHECK (btrim(numero_recu) <> ''),
    appareil_code        text NOT NULL,
    sequence             integer NOT NULL CONSTRAINT paiement_sequence_positive CHECK (sequence > 0),
    date_paiement        date NOT NULL,
    montant              bigint NOT NULL CONSTRAINT paiement_montant_positif CHECK (montant > 0),
    mode_paiement_id     uuid NOT NULL REFERENCES mode_paiement (id) ON DELETE RESTRICT,
    reference            text,
    payeur_nom           text NOT NULL CONSTRAINT paiement_payeur_non_vide CHECK (btrim(payeur_nom) <> ''),
    tuteur_id            uuid,
    encaisse_par         uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    statut               text NOT NULL DEFAULT 'valide' CONSTRAINT paiement_statut_valide
                             CHECK (statut IN ('valide', 'annule')),
    motif_annulation     text,
    annule_par           uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    annule_le            timestamptz,
    impressions          integer NOT NULL DEFAULT 0 CONSTRAINT paiement_impressions_positif CHECK (impressions >= 0),
    -- L'arrêté qui a compté l'encaissement, puis celui qui a compté son annulation.
    arrete_caisse_id     uuid,
    arrete_annulation_id uuid,
    CONSTRAINT paiement_annulation_coherente CHECK (
        (statut = 'annule') = (motif_annulation IS NOT NULL AND btrim(motif_annulation) <> '')
        AND (statut = 'annule') = (annule_par IS NOT NULL)
        AND (statut = 'annule') = (annule_le IS NOT NULL)),
    CONSTRAINT paiement_annulation_arretee CHECK (
        arrete_annulation_id IS NULL OR (statut = 'annule' AND arrete_caisse_id IS NOT NULL)),
    CONSTRAINT paiement_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT paiement_tuteur_fk FOREIGN KEY (tuteur_id, ecole_id)
        REFERENCES tuteur (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT paiement_arrete_fk FOREIGN KEY (arrete_caisse_id, ecole_id, annee_scolaire_id)
        REFERENCES arrete_caisse (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT paiement_arrete_annulation_fk FOREIGN KEY (arrete_annulation_id, ecole_id, annee_scolaire_id)
        REFERENCES arrete_caisse (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    -- Jamais supprimé, jamais réutilisé : unicités sans condition.
    CONSTRAINT paiement_numero_unique UNIQUE (ecole_id, numero_recu),
    CONSTRAINT paiement_sequence_unique UNIQUE (ecole_id, annee_scolaire_id, appareil_code, sequence),
    CONSTRAINT paiement_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('paiement');
SELECT outil_proteger_annee('paiement');
CREATE INDEX paiement_caisse ON paiement (annee_scolaire_id, encaisse_par, date_paiement)
    WHERE arrete_caisse_id IS NULL;
CREATE INDEX paiement_date ON paiement (annee_scolaire_id, date_paiement);

-- À l'encaissement : mode accepté, référence si exigée, date dans l'année, au bureau.
-- Ensuite, **jamais modifié** : seuls l'annulation, le compteur d'impressions et le
-- rattachement aux arrêtés changent (D66).
CREATE FUNCTION paiement_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    libres text[] := ARRAY['statut', 'motif_annulation', 'annule_par', 'annule_le', 'impressions',
                           'arrete_caisse_id', 'arrete_annulation_id',
                           'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NOT EXISTS (SELECT 1 FROM ecole_mode_paiement e
                        WHERE e.ecole_id = NEW.ecole_id AND e.mode_paiement_id = NEW.mode_paiement_id
                          AND e.deleted_at IS NULL) THEN
            RAISE EXCEPTION 'MODE_NON_ACCEPTE' USING ERRCODE = 'P0001';
        END IF;
        IF (SELECT m.reference_obligatoire FROM mode_paiement m WHERE m.id = NEW.mode_paiement_id)
           AND (NEW.reference IS NULL OR btrim(NEW.reference) = '') THEN
            RAISE EXCEPTION 'REFERENCE_OBLIGATOIRE' USING ERRCODE = 'P0001';
        END IF;
        IF NOT EXISTS (SELECT 1 FROM annee_scolaire a
                        WHERE a.id = NEW.annee_scolaire_id
                          AND NEW.date_paiement BETWEEN a.date_debut AND a.date_fin) THEN
            RAISE EXCEPTION 'DATE_HORS_ANNEE' USING ERRCODE = 'P0001';
        END IF;
        IF EXISTS (SELECT 1 FROM appareil a WHERE a.id = NEW.appareil_id AND a.type = 'mobile') THEN
            RAISE EXCEPTION 'ENCAISSEMENT_AU_BUREAU' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.statut <> 'valide' OR NEW.impressions <> 0 OR NEW.arrete_caisse_id IS NOT NULL THEN
            RAISE EXCEPTION 'PAIEMENT_FIGE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.deleted_at IS NOT NULL
       OR (to_jsonb(NEW) - libres) <> (to_jsonb(OLD) - libres)
       OR (OLD.statut = 'annule' AND (NEW.statut <> 'annule'
           OR NEW.motif_annulation IS DISTINCT FROM OLD.motif_annulation
           OR NEW.annule_par IS DISTINCT FROM OLD.annule_par
           OR NEW.annule_le IS DISTINCT FROM OLD.annule_le))
       OR (OLD.arrete_caisse_id IS NOT NULL AND NEW.arrete_caisse_id IS DISTINCT FROM OLD.arrete_caisse_id)
       OR (OLD.arrete_annulation_id IS NOT NULL
           AND NEW.arrete_annulation_id IS DISTINCT FROM OLD.arrete_annulation_id)
       OR NEW.impressions < OLD.impressions THEN
        RAISE EXCEPTION 'PAIEMENT_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER paiement_controle BEFORE INSERT OR UPDATE ON paiement
    FOR EACH ROW EXECUTE FUNCTION paiement_controler();

-- Ni un paiement ni ses lignes ne s'effacent, même par erreur (D66).
CREATE FUNCTION paiement_jamais_efface() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'PAIEMENT_FIGE' USING ERRCODE = 'P0001';
END;
$$;
CREATE TRIGGER paiement_efface BEFORE DELETE ON paiement
    FOR EACH ROW EXECUTE FUNCTION paiement_jamais_efface();

-- Un reçu se réimprime même l'année close : seul le compteur d'impressions bouge alors.
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    decision text[] := ARRAY['decision', 'niveau_suivant_id', 'serie_suivante_id', 'date_decision',
                             'observation', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    impression text[] := ARRAY['impressions', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'decision_fin_annee'
           AND to_jsonb(OLD) ->> 'decision' = 'en_attente_examen'
           AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'redouble')
           AND (to_jsonb(NEW) - decision) = (to_jsonb(OLD) - decision) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'paiement'
           AND (to_jsonb(NEW) - impression) = (to_jsonb(OLD) - impression) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- --- Lignes : un frais par ligne (D66) ----------------------------------------------------------
CREATE TABLE paiement_ligne (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    paiement_id       uuid NOT NULL,
    frais_du_id       uuid NOT NULL,
    montant           bigint NOT NULL CONSTRAINT paiement_ligne_montant_positif CHECK (montant > 0),
    CONSTRAINT paiement_ligne_paiement_fk FOREIGN KEY (paiement_id, ecole_id, annee_scolaire_id)
        REFERENCES paiement (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT paiement_ligne_frais_fk FOREIGN KEY (frais_du_id, ecole_id, annee_scolaire_id)
        REFERENCES frais_du (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT paiement_ligne_unique UNIQUE (paiement_id, frais_du_id)
);
SELECT outil_preparer_table('paiement_ligne');
SELECT outil_proteger_annee('paiement_ligne');
CREATE INDEX paiement_ligne_frais ON paiement_ligne (frais_du_id);

CREATE FUNCTION paiement_ligne_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION 'PAIEMENT_FIGE' USING ERRCODE = 'P0001';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM paiement p WHERE p.id = NEW.paiement_id AND p.statut = 'valide') THEN
        RAISE EXCEPTION 'PAIEMENT_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER paiement_ligne_controle BEFORE INSERT OR UPDATE ON paiement_ligne
    FOR EACH ROW EXECUTE FUNCTION paiement_ligne_controler();
CREATE TRIGGER paiement_ligne_efface BEFORE DELETE ON paiement_ligne
    FOR EACH ROW EXECUTE FUNCTION paiement_jamais_efface();

-- Les lignes font le montant du reçu (fin de transaction).
CREATE FUNCTION paiement_verifier(p uuid) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    IF (SELECT montant FROM paiement WHERE id = p)
       IS DISTINCT FROM (SELECT sum(l.montant) FROM paiement_ligne l WHERE l.paiement_id = p) THEN
        RAISE EXCEPTION 'PAIEMENT_INCOMPLET' USING ERRCODE = 'P0001';
    END IF;
END;
$$;
CREATE FUNCTION paiement_verifier_lignes() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM paiement_verifier(NEW.id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER paiement_lignes AFTER INSERT ON paiement
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION paiement_verifier_lignes();
CREATE FUNCTION paiement_ligne_verifier() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM paiement_verifier(NEW.paiement_id);
    PERFORM frais_du_verifier(NEW.frais_du_id);
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER paiement_ligne_compte AFTER INSERT ON paiement_ligne
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION paiement_ligne_verifier();

-- Une annulation rend dû ce qui était payé : les frais se revérifient (FRAIS_PAYE).
CREATE FUNCTION paiement_verifier_frais() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    f uuid;
BEGIN
    FOR f IN SELECT l.frais_du_id FROM paiement_ligne l WHERE l.paiement_id = NEW.id LOOP
        PERFORM frais_du_verifier(f);
    END LOOP;
    RETURN NULL;
END;
$$;
CREATE CONSTRAINT TRIGGER paiement_frais AFTER UPDATE OF statut ON paiement
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION paiement_verifier_frais();

-- --- Le compte d'un frais, avec les paiements (complète F2) ------------------------------------
-- Frais actif : réductions ≤ montant initial ; réductions + paiements valides ≤ montant
-- initial (pas de trop-perçu, D66) ; échéances = montant initial − réductions, ou aucune.
-- Frais annulé : aucun paiement valide (D63).
CREATE OR REPLACE FUNCTION frais_du_verifier(frais uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    f          frais_du%ROWTYPE;
    reductions bigint;
    verse      bigint;
    somme      bigint;
BEGIN
    SELECT * INTO f FROM frais_du WHERE id = frais;
    IF f.deleted_at IS NOT NULL THEN
        RETURN;
    END IF;
    SELECT coalesce(sum(l.montant), 0) INTO verse
      FROM paiement_ligne l JOIN paiement p ON p.id = l.paiement_id
     WHERE l.frais_du_id = frais AND p.statut = 'valide' AND l.deleted_at IS NULL;
    IF f.statut <> 'actif' THEN
        IF verse > 0 THEN
            RAISE EXCEPTION 'FRAIS_PAYE' USING ERRCODE = 'P0001';
        END IF;
        RETURN;
    END IF;
    SELECT coalesce(sum(r.montant), 0) INTO reductions FROM reduction r
     WHERE r.frais_du_id = frais AND r.statut = 'active' AND r.deleted_at IS NULL;
    IF reductions > f.montant_initial THEN
        RAISE EXCEPTION 'REDUCTION_TROP_ELEVEE' USING ERRCODE = 'P0001';
    END IF;
    IF reductions + verse > f.montant_initial THEN
        RAISE EXCEPTION 'TROP_PERCU' USING ERRCODE = 'P0001';
    END IF;
    SELECT sum(e.montant) INTO somme FROM echeance_eleve e
     WHERE e.frais_du_id = frais AND e.deleted_at IS NULL;
    IF somme IS NOT NULL AND somme <> f.montant_initial - reductions THEN
        RAISE EXCEPTION 'ECHEANCIER_INCOMPLET' USING ERRCODE = 'P0001';
    END IF;
END;
$$;
