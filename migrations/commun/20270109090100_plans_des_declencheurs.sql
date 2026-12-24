-- Relance des mesures (D-055) : un déclencheur PL/pgSQL garde le plan de ses requêtes pour la
-- session. Fait quand la table était presque vide (premier bulletin d'une clôture, premier
-- paiement d'un lot), ce plan parcourt toute la table, et le garde pour chaque ligne suivante :
-- clôturer 5 400 élèves relisait 86 000 fois la table des bulletins. Chaque déclencheur qui lit
-- une table refait donc son plan à chaque appel, sur la taille du moment.
-- Toute fonction de déclencheur créée ou remplacée plus tard le reprend (contrôlé par
-- `coeur/tests/schema.rs`).
DO $$
DECLARE
    f regprocedure;
BEGIN
    FOR f IN
        SELECT p.oid::regprocedure
          FROM pg_proc p
          JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname = 'public'
           AND p.prorettype = 'trigger'::regtype
           AND p.prolang = (SELECT oid FROM pg_language WHERE lanname = 'plpgsql')
           AND p.prosrc ~* '\mFROM\M'
    LOOP
        EXECUTE format('ALTER FUNCTION %s SET plan_cache_mode = force_custom_plan', f);
    END LOOP;
END;
$$;
