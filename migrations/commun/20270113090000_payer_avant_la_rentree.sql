-- D-089 : les familles réinscrivent et paient avant le premier jour de l'année. Un paiement
-- est permis dès que l'année est ouverte dans l'école, jamais à une date future (complète
-- D-033, qui permet déjà de payer après la fin).
CREATE OR REPLACE FUNCTION paiement_controler() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode = force_custom_plan AS $$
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
                          AND (NEW.date_paiement >= a.date_debut
                               OR (NEW.date_paiement >= (a.created_at AT TIME ZONE 'UTC')::date
                                   AND NEW.date_paiement <= current_date))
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

-- Une réinscription annulée retire ses frais : jamais un frais qui a reçu un paiement valide.
CREATE OR REPLACE FUNCTION public.frais_du_verifier(frais uuid)
 RETURNS void
 LANGUAGE plpgsql
AS $function$
DECLARE
    f          frais_du%ROWTYPE;
    reductions bigint;
    verse      bigint;
    somme      bigint;
BEGIN
    SELECT * INTO f FROM frais_du WHERE id = frais;
    SELECT coalesce(sum(l.montant), 0) INTO verse
      FROM paiement_ligne l JOIN paiement p ON p.id = l.paiement_id
     WHERE l.frais_du_id = frais AND p.statut = 'valide' AND l.deleted_at IS NULL;
    IF f.deleted_at IS NOT NULL THEN
        IF verse > 0 THEN
            RAISE EXCEPTION 'FRAIS_PAYE' USING ERRCODE = 'P0001';
        END IF;
        RETURN;
    END IF;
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
$function$;
