-- B32 (D-091) : classes et programme. Complète DATA_MODEL § programme, classe, attribution
-- (D13, D14, D15, D154).

-- Une classe ouverte par erreur se retire tant qu'elle n'a servi à rien.
CREATE FUNCTION classe_garder_contenu() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL OR OLD.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF EXISTS (SELECT 1 FROM inscription WHERE classe_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM evaluation WHERE classe_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM appel WHERE classe_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM bulletin WHERE classe_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM seance WHERE classe_id = NEW.id AND deleted_at IS NULL)
       OR EXISTS (SELECT 1 FROM message WHERE classe_id = NEW.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'CLASSE_UTILISEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER classe_contenu BEFORE UPDATE OF deleted_at ON classe
    FOR EACH ROW EXECUTE FUNCTION classe_garder_contenu();

-- Rien ne naît dans une classe retirée, même si le retrait passe pendant l'attente du verrou.
CREATE FUNCTION outil_classe_presente() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NEW.classe_id IS NOT NULL
       AND (SELECT deleted_at IS NOT NULL FROM classe WHERE id = NEW.classe_id FOR SHARE) THEN
        RAISE EXCEPTION 'CLASSE_RETIREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
DO $$
DECLARE
    t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['attribution', 'evaluation', 'appel', 'bulletin', 'seance', 'message',
                             'grille_cible'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE INSERT ON %I
                          FOR EACH ROW EXECUTE FUNCTION outil_classe_presente()',
                       t || '_classe_presente', t);
    END LOOP;
END $$;
CREATE TRIGGER inscription_classe_presente BEFORE INSERT OR UPDATE OF classe_id ON inscription
    FOR EACH ROW EXECUTE FUNCTION outil_classe_presente();

-- D15 : un seul enseignant par matière et par classe, que la ligne de programme soit celle de
-- toutes les séries ou celle de la série (D154). Une ligne retirée ne se confie pas.
CREATE FUNCTION attribution_controler_matiere() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    p programme%ROWTYPE;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO p FROM programme WHERE id = NEW.programme_id FOR SHARE;
    IF p.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'PROGRAMME_RETIRE' USING ERRCODE = 'P0001';
    END IF;
    IF EXISTS (SELECT 1 FROM attribution a JOIN programme q ON q.id = a.programme_id
                WHERE a.classe_id = NEW.classe_id AND a.deleted_at IS NULL AND a.id <> NEW.id
                  AND a.programme_id <> NEW.programme_id AND q.matiere_id = p.matiere_id) THEN
        RAISE EXCEPTION 'MATIERE_DEJA_ATTRIBUEE' USING ERRCODE = 'P0001';
    END IF;
    -- Une ligne de la série vient d'être posée : l'opération se rejoue et prend la bonne.
    IF TG_OP = 'INSERT' AND p.serie_id IS NULL
       AND EXISTS (SELECT 1 FROM programme q JOIN classe c ON c.id = NEW.classe_id
                    WHERE q.annee_scolaire_id = p.annee_scolaire_id AND q.niveau_id = p.niveau_id
                      AND q.matiere_id = p.matiere_id AND q.serie_id = c.serie_id
                      AND q.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'PROGRAMME_AUTRE_LIGNE' USING ERRCODE = '40001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER attribution_matiere BEFORE INSERT OR UPDATE OF programme_id, classe_id, deleted_at ON attribution
    FOR EACH ROW EXECUTE FUNCTION attribution_controler_matiere();

-- Une matière enseignée ne se retire pas du programme : ses notes perdraient leur coefficient.
CREATE FUNCTION programme_garder_attributions() RETURNS trigger
LANGUAGE plpgsql SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
       AND EXISTS (SELECT 1 FROM attribution WHERE programme_id = NEW.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'MATIERE_ATTRIBUEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER programme_attributions BEFORE UPDATE OF deleted_at ON programme
    FOR EACH ROW EXECUTE FUNCTION programme_garder_attributions();

-- Les données d'avant : l'enseignant posé sur la ligne commune passe à la ligne de la série.
UPDATE attribution a SET programme_id = s.id
  FROM programme g, programme s, classe c
 WHERE g.id = a.programme_id AND g.serie_id IS NULL AND c.id = a.classe_id
   AND s.annee_scolaire_id = g.annee_scolaire_id AND s.niveau_id = g.niveau_id
   AND s.matiere_id = g.matiere_id AND s.serie_id = c.serie_id AND s.deleted_at IS NULL
   AND a.deleted_at IS NULL
   AND (SELECT statut FROM annee_scolaire WHERE id = a.annee_scolaire_id) <> 'cloturee'
   AND NOT EXISTS (SELECT 1 FROM attribution b WHERE b.classe_id = a.classe_id
                      AND b.programme_id = s.id AND b.deleted_at IS NULL);
