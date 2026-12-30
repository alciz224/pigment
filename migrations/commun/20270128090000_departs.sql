-- B49 (D-109) : départs et exeats. Complète inscription (D22) et transfert (D26, D-044).

-- Pourquoi l'élève a arrêté l'école, si on le sait. Le motif d'un exeat est sur l'exeat, celui
-- d'une exclusion sur la sanction.
ALTER TABLE inscription
    ADD COLUMN motif_sortie text
        CONSTRAINT inscription_motif_sortie_court CHECK (length(motif_sortie) <= 500),
    ADD CONSTRAINT inscription_motif_sortie_coherent
        CHECK (motif_sortie IS NULL OR statut = 'abandon');

-- Un élève exclu demande aussi son exeat pour s'inscrire ailleurs : il reste « exclu » ici.
CREATE OR REPLACE FUNCTION transfert_controler() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    i record;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.inscription_id, NEW.code, NEW.date_emission, NEW.ecole_id, NEW.annee_scolaire_id)
           IS DISTINCT FROM
           (OLD.inscription_id, OLD.code, OLD.date_emission, OLD.ecole_id, OLD.annee_scolaire_id) THEN
            RAISE EXCEPTION 'TRANSFERT_FIGE' USING ERRCODE = 'P0001';
        END IF;
        IF OLD.statut = 'annule' THEN
            RAISE EXCEPTION 'TRANSFERT_ANNULE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL THEN
            RAISE EXCEPTION 'TRANSFERT_FIGE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    IF NEW.statut = 'emis' THEN
        SELECT statut, date_sortie INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
        IF i.statut NOT IN ('transfere', 'exclu')
           OR i.date_sortie IS DISTINCT FROM NEW.date_emission THEN
            RAISE EXCEPTION 'EXEAT_SANS_DEPART' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
