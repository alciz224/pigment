-- Outils communs à toutes les tables (DATA_MODEL.md § 1, ARCHITECTURE.md § 6).
-- Présent dans les deux serveurs.

CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE EXTENSION IF NOT EXISTS citext;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- ---------------------------------------------------------------------------
-- Journal des modifications (portée locale : propre à chaque base, ne circule pas).
-- Chaque écriture y ajoute une ligne sans numéro ; le numéro (seq) est attribué au
-- moment de la validation, sous verrou, pour que l'ordre des numéros soit l'ordre
-- des validations (parade au risque K12).
-- ---------------------------------------------------------------------------
CREATE SEQUENCE journal_seq AS bigint;

CREATE TABLE journal_modification (
    numero      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    seq         bigint CONSTRAINT journal_modification_seq_unique UNIQUE,
    txid        xid8 NOT NULL DEFAULT pg_current_xact_id(),
    table_nom   text NOT NULL,
    ligne_id    uuid NOT NULL,
    version     bigint NOT NULL,
    ecrit_le    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX journal_modification_a_numeroter
    ON journal_modification (txid) WHERE seq IS NULL;

CREATE FUNCTION outil_journaliser() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO journal_modification (table_nom, ligne_id, version)
    VALUES (TG_TABLE_NAME, NEW.id, NEW.version);
    RETURN NULL;
END;
$$;

-- Appelée à la validation (déclencheur différé). Le verrou consultatif est tenu
-- jusqu'à la fin de la validation : une autre transaction qui valide en même temps
-- attend, puis obtient forcément des numéros plus grands.
CREATE FUNCTION outil_numeroter_journal() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(7340120001);
    UPDATE journal_modification
       SET seq = nextval('journal_seq')
     WHERE seq IS NULL
       AND txid = pg_current_xact_id();
    RETURN NULL;
END;
$$;

CREATE CONSTRAINT TRIGGER journal_modification_numeroter
    AFTER INSERT ON journal_modification
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION outil_numeroter_journal();

-- ---------------------------------------------------------------------------
-- Colonnes communes : updated_at et version tenus par la base.
-- Une écriture qui fournit elle-même une version plus grande (réception d'une
-- synchronisation, tranche T3) la garde ; sinon la version augmente de 1.
-- ---------------------------------------------------------------------------
CREATE FUNCTION outil_colonnes_communes() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.id <> OLD.id OR NEW.created_at <> OLD.created_at THEN
        RAISE EXCEPTION 'IDENTIFIANT_IMMUABLE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.version <= OLD.version THEN
        NEW.version := OLD.version + 1;
    END IF;
    NEW.updated_at := now();
    RETURN NEW;
END;
$$;

-- Une ligne qui ne se modifie ni ne s'efface jamais (historique, traces).
CREATE FUNCTION outil_interdire_modification() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'TRACE_IMMUABLE' USING ERRCODE = 'P0001';
END;
$$;

-- Ajoute les colonnes communes et les déclencheurs à une table déjà créée avec son id.
-- Les clés vers appareil et utilisateur sont posées par outil_lier_auteurs(), une fois
-- ces deux tables créées.
CREATE FUNCTION outil_preparer_table(t text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    EXECUTE format(
        'ALTER TABLE %I
           ADD COLUMN created_at  timestamptz NOT NULL DEFAULT now(),
           ADD COLUMN updated_at  timestamptz NOT NULL DEFAULT now(),
           ADD COLUMN version     bigint NOT NULL DEFAULT 1 CONSTRAINT %I CHECK (version >= 1),
           ADD COLUMN deleted_at  timestamptz,
           ADD COLUMN appareil_id uuid,
           ADD COLUMN modifie_par uuid',
        t, t || '_version_positive');
    EXECUTE format(
        'CREATE TRIGGER %I BEFORE UPDATE ON %I
           FOR EACH ROW EXECUTE FUNCTION outil_colonnes_communes()',
        t || '_colonnes_communes', t);
    EXECUTE format(
        'CREATE TRIGGER %I AFTER INSERT OR UPDATE ON %I
           FOR EACH ROW EXECUTE FUNCTION outil_journaliser()',
        t || '_journal', t);
    IF to_regclass('appareil') IS NOT NULL AND to_regclass('utilisateur') IS NOT NULL THEN
        PERFORM outil_lier_auteurs_de(t);
    END IF;
END;
$$;

-- Référentiel national : colonnes communes + code métier unique + actif (D05).
CREATE FUNCTION outil_preparer_referentiel(t text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    EXECUTE format(
        'ALTER TABLE %I
           ADD COLUMN code  text NOT NULL CONSTRAINT %I CHECK (btrim(code) <> %L),
           ADD COLUMN actif boolean NOT NULL DEFAULT true',
        t, t || '_code_non_vide', '');
    EXECUTE format(
        'CREATE UNIQUE INDEX %I ON %I (code) WHERE deleted_at IS NULL',
        t || '_code_unique', t);
END;
$$;

CREATE FUNCTION outil_lier_auteurs_de(t text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    EXECUTE format(
        'ALTER TABLE %I
           ADD CONSTRAINT %I FOREIGN KEY (appareil_id) REFERENCES appareil (id) ON DELETE RESTRICT,
           ADD CONSTRAINT %I FOREIGN KEY (modifie_par) REFERENCES utilisateur (id) ON DELETE RESTRICT',
        t, t || '_appareil_fk', t || '_modifie_par_fk');
END;
$$;

-- Pose les clés d'auteur sur toutes les tables qui ont les colonnes communes et ne les
-- ont pas encore (tables créées avant appareil et utilisateur).
CREATE FUNCTION outil_lier_auteurs() RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    t text;
BEGIN
    FOR t IN
        SELECT c.table_name
          FROM information_schema.columns c
         WHERE c.table_schema = current_schema()
           AND c.column_name = 'modifie_par'
           AND NOT EXISTS (
                 SELECT 1 FROM pg_constraint k
                  WHERE k.conname = c.table_name || '_modifie_par_fk')
    LOOP
        PERFORM outil_lier_auteurs_de(t);
    END LOOP;
END;
$$;
