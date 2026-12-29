-- Ce que la famille voit d'une sanction est décidé quand on la prononce (DATA_MODEL § Discipline,
-- D120 ; D-099). Changer ensuite la règle du type ne montre pas d'anciennes sanctions, dont le motif
-- a été écrit pour l'école, et n'en cache pas que la famille connaît déjà.
ALTER TABLE sanction ADD COLUMN visible_famille boolean;

-- Les sanctions déjà prononcées gardent ce qu'elles montraient, années closes et annulées comprises.
ALTER TABLE sanction DISABLE TRIGGER USER;
UPDATE sanction s SET visible_famille = t.visible_portail
  FROM type_sanction t WHERE t.id = s.type_sanction_id;
ALTER TABLE sanction ENABLE TRIGGER USER;
ALTER TABLE sanction ALTER COLUMN visible_famille SET NOT NULL;

-- Toujours actif, même pendant la synchronisation : une école pas encore mise à jour envoie ses
-- sanctions sans cette colonne ; elles prennent alors la règle de leur type, une fois pour toutes.
CREATE FUNCTION sanction_visibilite() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode = force_custom_plan AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND current_setting('session_replication_role') <> 'replica' THEN
        NEW.visible_famille := OLD.visible_famille;
    ELSIF NEW.visible_famille IS NULL THEN
        SELECT t.visible_portail INTO NEW.visible_famille
          FROM type_sanction t WHERE t.id = NEW.type_sanction_id;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER sanction_visibilite BEFORE INSERT OR UPDATE ON sanction
    FOR EACH ROW EXECUTE FUNCTION sanction_visibilite();
ALTER TABLE sanction ENABLE ALWAYS TRIGGER sanction_visibilite;
