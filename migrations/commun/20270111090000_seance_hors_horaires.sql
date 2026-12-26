-- E-107 (D-080) : une séance d'une version en préparation, restée hors des horaires de sa classe,
-- était refusée à toute écriture. Changer l'enseignant de la matière échouait alors en entier.
-- La place n'est plus contrôlée que lorsqu'elle change.
CREATE OR REPLACE FUNCTION seance_controler()
 RETURNS trigger
 LANGUAGE plpgsql
 SET plan_cache_mode TO 'force_custom_plan'
AS $function$
DECLARE
    v text;
    d creneau%ROWTYPE;
    f creneau%ROWTYPE;
BEGIN
    SELECT statut INTO v FROM version_emploi_du_temps WHERE id = NEW.version_id FOR SHARE;
    IF v NOT IN ('brouillon', 'en_consultation') THEN
        RAISE EXCEPTION 'VERSION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.version_id <> OLD.version_id THEN
        RAISE EXCEPTION 'VERSION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    -- Sans changer de place, elle garde la sienne, même sortie des horaires de sa classe : elle
    -- peut changer d'enseignant ou de salle, être fixée, en attendant d'être déplacée (E-107).
    IF TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL
       AND (NEW.creneau_debut_id, NEW.creneau_fin_id, NEW.jour, NEW.classe_id)
         = (OLD.creneau_debut_id, OLD.creneau_fin_id, OLD.jour, OLD.classe_id) THEN
        NEW.heure_debut := OLD.heure_debut;
        NEW.heure_fin := OLD.heure_fin;
        RETURN NEW;
    END IF;
    SELECT * INTO d FROM creneau WHERE id = NEW.creneau_debut_id AND deleted_at IS NULL;
    SELECT * INTO f FROM creneau WHERE id = NEW.creneau_fin_id AND deleted_at IS NULL;
    IF d.id IS NULL OR f.id IS NULL OR d.grille_id <> f.grille_id
       OR d.grille_id IS DISTINCT FROM edt_grille_de(NEW.classe_id) THEN
        RAISE EXCEPTION 'CRENEAU_HORS_GRILLE' USING ERRCODE = 'P0001';
    END IF;
    IF d.jour <> f.jour OR d.jour <> NEW.jour OR d.heure_debut > f.heure_debut THEN
        RAISE EXCEPTION 'CRENEAUX_INCOHERENTS' USING ERRCODE = 'P0001';
    END IF;
    IF EXISTS (SELECT 1 FROM creneau p WHERE p.grille_id = d.grille_id AND p.jour = d.jour
                 AND p.deleted_at IS NULL AND p.type = 'pause'
                 AND p.heure_debut >= d.heure_debut AND p.heure_fin <= f.heure_fin) THEN
        RAISE EXCEPTION 'SEANCE_SUR_PAUSE' USING ERRCODE = 'P0001';
    END IF;
    NEW.heure_debut := d.heure_debut;
    NEW.heure_fin := f.heure_fin;
    RETURN NEW;
END;
$function$;
