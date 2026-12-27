-- E-120 (D-084) : la dispense suit l'élève dans ses changements de classe (D-028), mais ses dates
-- étaient comparées à la seule inscription courante : à cheval sur un changement de classe, elle
-- était refusée, et une ancienne ne pouvait plus être prolongée ni écourtée. Rien n'empêchait non
-- plus qu'elle dépasse la fin de l'année scolaire. Les dates se comparent maintenant à tout le
-- temps passé par l'élève dans l'école cette année-là, et la matière au programme d'une de ses
-- classes. La règle des notes « dispensé » ne change pas.
CREATE OR REPLACE FUNCTION dispense_controler() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan'
AS $$
DECLARE
    i inscription%ROWTYPE;
    entree date;
    sortie date;
BEGIN
    -- Retirée ou raccourcie : aucune note « dispensé » ne doit rester sans appui.
    IF TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL AND EXISTS (
               SELECT 1 FROM note n
                 JOIN evaluation e ON e.id = n.evaluation_id AND e.deleted_at IS NULL
                 JOIN attribution a ON a.id = e.attribution_id
                 JOIN programme p ON p.id = a.programme_id
                WHERE n.statut = 'dispense' AND n.deleted_at IS NULL
                  AND p.matiere_id = OLD.matiere_id
                  AND e.date BETWEEN OLD.date_debut AND OLD.date_fin
                  AND OLD.inscription_id IN (SELECT inscriptions_de_la_chaine(n.inscription_id))
                  AND NOT dispense_couvre(n.inscription_id, p.matiere_id, e.date)) THEN
        RAISE EXCEPTION 'DISPENSE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    SELECT min(x.date_entree), max(coalesce(x.date_sortie, y.date_fin)) INTO entree, sortie
      FROM inscription x JOIN annee_scolaire y ON y.id = x.annee_scolaire_id
     WHERE x.eleve_id = i.eleve_id AND x.annee_scolaire_id = i.annee_scolaire_id
       AND x.ecole_id = i.ecole_id AND x.deleted_at IS NULL;
    IF NEW.date_debut < entree OR NEW.date_fin > sortie THEN
        RAISE EXCEPTION 'DISPENSE_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM inscription x
                     JOIN classe c ON c.id = x.classe_id
                     JOIN programme p
                       ON p.annee_scolaire_id = c.annee_scolaire_id AND p.niveau_id = c.niveau_id
                      AND (p.serie_id IS NULL OR p.serie_id = c.serie_id) AND p.deleted_at IS NULL
                    WHERE x.eleve_id = i.eleve_id AND x.annee_scolaire_id = i.annee_scolaire_id
                      AND x.ecole_id = i.ecole_id AND x.deleted_at IS NULL
                      AND p.matiere_id = NEW.matiere_id) THEN
        RAISE EXCEPTION 'MATIERE_HORS_PROGRAMME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
