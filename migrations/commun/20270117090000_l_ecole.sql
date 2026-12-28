-- B34 (D-093) : « L'école ». Complète DATA_MODEL § ecole_cycle et salle (D-012, D-052, D102).

-- Un cycle ne se retire pas non plus tant que des élèves y sont inscrits : ils peuvent l'être
-- avant tout calendrier (D97). Reprend la fonction de 20270106090000, avec cette condition.
CREATE OR REPLACE FUNCTION ecole_cycle_controler_retrait() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND (
        EXISTS (SELECT 1 FROM calendrier c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                 WHERE c.ecole_id = NEW.ecole_id AND c.cycle_id = NEW.cycle_id
                   AND c.deleted_at IS NULL AND a.statut <> 'cloturee')
        OR EXISTS (SELECT 1 FROM programme p JOIN annee_scolaire a ON a.id = p.annee_scolaire_id
                    WHERE p.ecole_id = NEW.ecole_id AND p.cycle_id = NEW.cycle_id
                      AND p.deleted_at IS NULL AND a.statut <> 'cloturee')
        OR EXISTS (SELECT 1 FROM inscription i JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
                    WHERE i.ecole_id = NEW.ecole_id AND i.cycle_id = NEW.cycle_id
                      AND i.deleted_at IS NULL AND a.statut <> 'cloturee')) THEN
        RAISE EXCEPTION 'CYCLE_UTILISE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;

-- Rien ne naît dans un cycle retiré, même si le retrait passe pendant l'attente du verrou.
CREATE FUNCTION outil_cycle_propose() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL
       AND (SELECT deleted_at IS NOT NULL FROM ecole_cycle
             WHERE ecole_id = NEW.ecole_id AND cycle_id = NEW.cycle_id FOR SHARE) THEN
        RAISE EXCEPTION 'CYCLE_RETIRE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['calendrier', 'programme', 'inscription'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT ON %I
                          FOR EACH ROW EXECUTE FUNCTION outil_cycle_propose()',
                       t || '_cycle_propose', t);
    END LOOP;
END $$;

-- Une salle se retire quand plus rien ne s'y passe : ni classe d'une année ouverte, ni séance
-- d'un emploi du temps qui vaut encore ou se prépare, ni changement à venir. L'histoire reste.
CREATE FUNCTION salle_controler_retrait() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND (
        EXISTS (SELECT 1 FROM classe c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                 WHERE c.salle_id = NEW.id AND c.deleted_at IS NULL AND a.statut <> 'cloturee')
        OR EXISTS (SELECT 1 FROM seance s
                     JOIN version_emploi_du_temps v ON v.id = s.version_id
                     JOIN annee_scolaire a ON a.id = v.annee_scolaire_id
                    WHERE s.salle_id = NEW.id AND s.deleted_at IS NULL AND v.deleted_at IS NULL
                      AND a.statut <> 'cloturee'
                      AND (v.statut <> 'remplacee' OR v.date_fin >= current_date))
        OR EXISTS (SELECT 1 FROM modification_seance m
                     JOIN annee_scolaire a ON a.id = m.annee_scolaire_id
                    WHERE m.salle_id = NEW.id AND m.deleted_at IS NULL AND a.statut <> 'cloturee'
                      AND coalesce(m.nouvelle_date, m.date) >= current_date)) THEN
        RAISE EXCEPTION 'SALLE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER salle_retrait BEFORE UPDATE OF deleted_at ON salle
    FOR EACH ROW EXECUTE FUNCTION salle_controler_retrait();

CREATE FUNCTION outil_salle_presente() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NEW.salle_id IS NOT NULL
       AND (TG_OP = 'INSERT' OR NEW.salle_id IS DISTINCT FROM OLD.salle_id)
       AND (SELECT deleted_at IS NOT NULL FROM salle WHERE id = NEW.salle_id FOR SHARE) THEN
        RAISE EXCEPTION 'SALLE_RETIREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['classe', 'seance', 'modification_seance'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT OR UPDATE OF salle_id ON %I
                          FOR EACH ROW EXECUTE FUNCTION outil_salle_presente()',
                       t || '_salle_presente', t);
    END LOOP;
END $$;
CREATE INDEX classe_salle ON classe (salle_id) WHERE salle_id IS NOT NULL;
CREATE INDEX seance_salle ON seance (salle_id) WHERE salle_id IS NOT NULL;
