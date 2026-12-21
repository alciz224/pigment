-- Finances, sous-étape F4 (DATA_MODEL.md § 11 ; D68, D143) : politiques d'impayés,
-- dérogations ; arriérés payables après la fin de l'année (choix du porteur du projet,
-- 2026-12-21).

-- --- Politiques d'impayés (D68) ------------------------------------------------------------------
CREATE TABLE politique_impaye (
    id                   uuid PRIMARY KEY,
    ecole_id             uuid NOT NULL,
    annee_scolaire_id    uuid NOT NULL,
    -- Vide : tous les types de frais.
    type_frais_id        uuid,
    consequence          text NOT NULL CONSTRAINT politique_impaye_consequence_valide
                             CHECK (consequence IN ('alerte', 'bloquer_delivrance_bulletin',
                                                    'bloquer_reinscription', 'signaler_exclusion')),
    jours_apres_echeance integer NOT NULL DEFAULT 0
                             CONSTRAINT politique_impaye_delai_positif CHECK (jours_apres_echeance >= 0),
    montant_minimum      bigint CONSTRAINT politique_impaye_minimum_positif
                             CHECK (montant_minimum IS NULL OR montant_minimum > 0),
    actif                boolean NOT NULL DEFAULT true,
    CONSTRAINT politique_impaye_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT politique_impaye_type_fk FOREIGN KEY (type_frais_id, ecole_id)
        REFERENCES type_frais (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('politique_impaye');
SELECT outil_proteger_annee('politique_impaye');
-- Une politique par (année, conséquence, type) : deux délais pour la même paire feraient
-- dépendre le blocage de l'ordre de lecture (référence). Vide = tous, compté comme une valeur.
CREATE UNIQUE INDEX politique_impaye_unique
    ON politique_impaye (ecole_id, annee_scolaire_id, consequence, type_frais_id) NULLS NOT DISTINCT
    WHERE deleted_at IS NULL;

-- --- Dérogations (D68, D143) ---------------------------------------------------------------------
CREATE TABLE derogation_impaye (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    eleve_id          uuid NOT NULL,
    consequence       text NOT NULL CONSTRAINT derogation_impaye_consequence_valide
                          CHECK (consequence IN ('alerte', 'bloquer_delivrance_bulletin',
                                                 'bloquer_reinscription', 'signaler_exclusion')),
    motif             text NOT NULL CONSTRAINT derogation_impaye_motif_non_vide CHECK (btrim(motif) <> ''),
    -- Vide : sans fin.
    date_fin          date,
    accordee_par      uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    statut            text NOT NULL DEFAULT 'active' CONSTRAINT derogation_impaye_statut_valide
                          CHECK (statut IN ('active', 'retiree')),
    retiree_par       uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    retiree_le        timestamptz,
    CONSTRAINT derogation_impaye_retrait_coherent CHECK (
        (statut = 'retiree') = (retiree_par IS NOT NULL)
        AND (statut = 'retiree') = (retiree_le IS NOT NULL)),
    CONSTRAINT derogation_impaye_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id, eleve_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id, eleve_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('derogation_impaye');
SELECT outil_proteger_annee('derogation_impaye');
-- Une dérogation active par élève, année et conséquence (une nouvelle remplace l'ancienne).
CREATE UNIQUE INDEX derogation_impaye_active_unique
    ON derogation_impaye (ecole_id, annee_scolaire_id, eleve_id, consequence)
    WHERE statut = 'active' AND deleted_at IS NULL;

-- Retirée, elle ne revient pas ; rien d'autre ne change ensuite que son retrait.
CREATE FUNCTION derogation_impaye_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    libres text[] := ARRAY['statut', 'retiree_par', 'retiree_le',
                           'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    IF OLD.statut = 'retiree'
       OR NEW.deleted_at IS NOT NULL
       OR (to_jsonb(NEW) - libres) <> (to_jsonb(OLD) - libres) THEN
        RAISE EXCEPTION 'DEROGATION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER derogation_impaye_controle BEFORE UPDATE ON derogation_impaye
    FOR EACH ROW EXECUTE FUNCTION derogation_impaye_controler();

-- --- Arriérés : un paiement après la fin de l'année, même close ---------------------------------
-- Le verrou de clôture laisse passer les paiements, leurs lignes et les dérogations : le
-- déclencheur du paiement garde ses propres règles (figé sauf annulation, impressions,
-- rattachement), et les frais, réductions et échéanciers restent figés.
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    decision text[] := ARRAY['decision', 'niveau_suivant_id', 'serie_suivante_id', 'date_decision',
                             'observation', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_TABLE_NAME IN ('paiement', 'paiement_ligne', 'derogation_impaye') THEN
            RETURN NEW;
        END IF;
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
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- La date d'un paiement : dans l'année, ou après sa fin sans être dans le futur (arriéré).
CREATE OR REPLACE FUNCTION paiement_controler() RETURNS trigger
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
                          AND NEW.date_paiement >= a.date_debut
                          AND (NEW.date_paiement <= a.date_fin
                               OR NEW.date_paiement <= current_date)) THEN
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

-- Un arriéré entre dans l'arrêté du jour, celui de l'année en cours : le lien ne porte
-- plus l'année, seulement l'école.
ALTER TABLE arrete_caisse ADD CONSTRAINT arrete_caisse_id_ecole_unique UNIQUE (id, ecole_id);
ALTER TABLE paiement DROP CONSTRAINT paiement_arrete_fk;
ALTER TABLE paiement DROP CONSTRAINT paiement_arrete_annulation_fk;
ALTER TABLE paiement ADD CONSTRAINT paiement_arrete_fk FOREIGN KEY (arrete_caisse_id, ecole_id)
    REFERENCES arrete_caisse (id, ecole_id) ON DELETE RESTRICT;
ALTER TABLE paiement ADD CONSTRAINT paiement_arrete_annulation_fk FOREIGN KEY (arrete_annulation_id, ecole_id)
    REFERENCES arrete_caisse (id, ecole_id) ON DELETE RESTRICT;
CREATE INDEX paiement_a_arreter ON paiement (ecole_id, encaisse_par, date_paiement)
    WHERE arrete_caisse_id IS NULL;
