-- Phase 8, F1 (D-052) : recherche des tuteurs sans accents ; retrait d'un cycle et
-- suppression d'un calendrier, gardés par la base.

-- Forme de recherche d'un texte : minuscules, sans accents (lettres latines courantes),
-- espaces réduits. Immuable (unaccent ne l'est pas) : utilisable dans une colonne générée.
-- Même résultat que `domaine::texte::cle_de_comparaison` sur ces lettres.
CREATE FUNCTION outil_cle_recherche(t text) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT btrim(regexp_replace(
        translate(lower(t),
                  'àáâãäåāăąçćčďèéêëēĕėęěìíîïĩīĭįıñńňòóôõöøōŏőŕřśšşťùúûüũūŭůűųýÿžźż',
                  'aaaaaaaaacccdeeeeeeeeeiiiiiiiiinnnooooooooorrssstuuuuuuuuuuyyzzz'),
        '\s+', ' ', 'g'))
$$;

-- Générée : rien à écrire côté Rust, rien ne voyage (chaque base la calcule).
ALTER TABLE tuteur ADD COLUMN nom_recherche text
    GENERATED ALWAYS AS (outil_cle_recherche(nom || ' ' || prenom)) STORED;
CREATE INDEX tuteur_nom_recherche ON tuteur (ecole_id, nom_recherche) WHERE deleted_at IS NULL;

-- Un cycle ne se retire pas tant qu'une année non clôturée l'organise (calendrier ou
-- programme vivant) ; l'histoire des années clôturées reste.
CREATE FUNCTION ecole_cycle_controler_retrait() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND (
        EXISTS (SELECT 1 FROM calendrier c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
                 WHERE c.ecole_id = NEW.ecole_id AND c.cycle_id = NEW.cycle_id
                   AND c.deleted_at IS NULL AND a.statut <> 'cloturee')
        OR EXISTS (SELECT 1 FROM programme p JOIN annee_scolaire a ON a.id = p.annee_scolaire_id
                    WHERE p.ecole_id = NEW.ecole_id AND p.cycle_id = NEW.cycle_id
                      AND p.deleted_at IS NULL AND a.statut <> 'cloturee')) THEN
        RAISE EXCEPTION 'CYCLE_UTILISE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER ecole_cycle_controler_retrait BEFORE UPDATE OF deleted_at ON ecole_cycle
    FOR EACH ROW EXECUTE FUNCTION ecole_cycle_controler_retrait();

-- Un calendrier ne se supprime pas s'il porte des classes, des évaluations ou des bulletins.
CREATE FUNCTION calendrier_controler_suppression() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND (
        EXISTS (SELECT 1 FROM classe k
                 WHERE k.annee_scolaire_id = NEW.annee_scolaire_id AND k.cycle_id = NEW.cycle_id
                   AND k.deleted_at IS NULL)
        OR EXISTS (SELECT 1 FROM evaluation e WHERE e.calendrier_id = NEW.id AND e.deleted_at IS NULL)
        OR EXISTS (SELECT 1 FROM bulletin b WHERE b.calendrier_id = NEW.id AND b.deleted_at IS NULL)) THEN
        RAISE EXCEPTION 'CALENDRIER_UTILISE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER calendrier_controler_suppression BEFORE UPDATE OF deleted_at ON calendrier
    FOR EACH ROW EXECUTE FUNCTION calendrier_controler_suppression();

-- Un calendrier supprimé ne doit pas empêcher d'en rouvrir un pour le même cycle : l'unicité
-- devient partielle. Elle ne peut plus servir de cible à la clé des classes : la règle « pas
-- de classe sans le calendrier de son cycle » passe dans un déclencheur (même message).
ALTER TABLE classe DROP CONSTRAINT classe_calendrier_fk;
ALTER TABLE calendrier DROP CONSTRAINT calendrier_cycle_unique;
CREATE UNIQUE INDEX calendrier_cycle_unique ON calendrier (annee_scolaire_id, cycle_id)
    WHERE deleted_at IS NULL;

CREATE FUNCTION classe_controler_calendrier() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NOT EXISTS (
        SELECT 1 FROM calendrier c
         WHERE c.annee_scolaire_id = NEW.annee_scolaire_id AND c.cycle_id = NEW.cycle_id
           AND c.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'CALENDRIER_MANQUANT' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER classe_controler_calendrier
    BEFORE INSERT OR UPDATE OF annee_scolaire_id, cycle_id, deleted_at ON classe
    FOR EACH ROW EXECUTE FUNCTION classe_controler_calendrier();
