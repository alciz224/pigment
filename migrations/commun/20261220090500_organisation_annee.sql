-- Tranche T1 — Organisation de l'année (DATA_MODEL.md § 4 ; référence section 7).
-- D11, D12, D13, D14, D15, D16, D40, D42, D90, D154, D156, D158, D164, D175, D177.
--
-- Toutes ces tables sont de portée « école + année » : elles existent sur les deux serveurs.
-- Les règles qui protègent l'historique sont tenues ici, par la base :
--   * une seule année en cours par école (index unique partiel, D90) ;
--   * le statut d'une année n'avance que dans un sens, et une année clôturée ne change plus ;
--   * aucune écriture dans une année clôturée (déclencheur qui verrouille la ligne de l'année
--     en partage : une clôture simultanée attend la fin de l'écriture, et inversement) ;
--   * les périodes d'un calendrier ne se chevauchent pas et restent dans l'année.

-- Année scolaire d'une école ---------------------------------------------------------
CREATE TABLE annee_scolaire (
    id                  uuid PRIMARY KEY,
    ecole_id            uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    annee_id            uuid NOT NULL REFERENCES annee (id) ON DELETE RESTRICT,
    date_debut          date NOT NULL,
    date_fin            date NOT NULL,
    statut              text NOT NULL DEFAULT 'preparation' CONSTRAINT annee_scolaire_statut_valide
                            CHECK (statut IN ('preparation', 'en_cours', 'cloturee')),
    -- 1 = lundi … 7 = dimanche (D175) ; au moins un jour de cours dans la semaine.
    jours_de_repos      smallint[] NOT NULL DEFAULT '{7}' CONSTRAINT annee_scolaire_jours_de_repos_valide
                            CHECK (jours_de_repos <@ '{1,2,3,4,5,6,7}'::smallint[]
                                   AND cardinality(jours_de_repos) <= 6),
    delai_abandon_jours smallint NOT NULL DEFAULT 30 CONSTRAINT annee_scolaire_delai_abandon_positif
                            CHECK (delai_abandon_jours >= 0),
    cloturee_le         timestamptz,
    cloturee_par        uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT annee_scolaire_dates_ordre CHECK (date_fin > date_debut),
    CONSTRAINT annee_scolaire_cloture_coherente CHECK (
        (statut = 'cloturee') = (cloturee_le IS NOT NULL)
        AND (cloturee_le IS NULL) = (cloturee_par IS NULL)),
    CONSTRAINT annee_scolaire_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('annee_scolaire');
CREATE UNIQUE INDEX annee_scolaire_annee_unique ON annee_scolaire (ecole_id, annee_id)
    WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX annee_scolaire_en_cours_unique ON annee_scolaire (ecole_id)
    WHERE statut = 'en_cours' AND deleted_at IS NULL;

-- Le statut avance dans un seul sens ; une année clôturée ne se modifie plus ; ses dates
-- ne peuvent pas laisser une période de calendrier dehors.
CREATE FUNCTION annee_scolaire_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.statut = 'cloturee' THEN
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut <> OLD.statut
       AND NOT (OLD.statut = 'preparation' AND NEW.statut = 'en_cours')
       AND NOT (OLD.statut = 'en_cours' AND NEW.statut = 'cloturee') THEN
        RAISE EXCEPTION 'PASSAGE_DE_STATUT_INTERDIT' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.date_debut, NEW.date_fin) IS DISTINCT FROM (OLD.date_debut, OLD.date_fin)
       AND EXISTS (SELECT 1 FROM calendrier_periode p
                    WHERE p.annee_scolaire_id = NEW.id AND p.deleted_at IS NULL
                      AND (p.date_debut < NEW.date_debut OR p.date_fin > NEW.date_fin)) THEN
        RAISE EXCEPTION 'PERIODE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Toute écriture dans une table annuelle : l'année existe et n'est pas clôturée. La ligne de
-- l'année est verrouillée en partage jusqu'à la fin de la transaction.
CREATE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s text;
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION outil_proteger_annee(t text) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
    EXECUTE format(
        'CREATE TRIGGER %I BEFORE INSERT OR UPDATE ON %I
           FOR EACH ROW EXECUTE FUNCTION outil_annee_ouverte()',
        t || '_annee_ouverte', t);
END;
$$;

-- Calendrier : découpage de l'année pour un cycle (D11, D40, D158) -------------------
CREATE TABLE calendrier (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    cycle_id          uuid NOT NULL,
    type_periode_id   uuid NOT NULL REFERENCES type_periode (id) ON DELETE RESTRICT,
    base_notation     numeric(5,2) NOT NULL CONSTRAINT calendrier_base_notation_positive
                          CHECK (base_notation > 0),
    afficher_rang     boolean NOT NULL DEFAULT true,
    CONSTRAINT calendrier_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    -- Le cycle est proposé par l'école.
    CONSTRAINT calendrier_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT,
    -- Un calendrier par cycle et par année ; cible de la clé des classes (pas de classe sans
    -- calendrier). Un calendrier ne se supprime pas : contrainte sans condition.
    CONSTRAINT calendrier_cycle_unique UNIQUE (annee_scolaire_id, cycle_id),
    CONSTRAINT calendrier_id_type_unique UNIQUE (id, type_periode_id),
    CONSTRAINT calendrier_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('calendrier');
SELECT outil_proteger_annee('calendrier');

-- Période datée d'un calendrier (D12, D42) --------------------------------------------
CREATE TABLE calendrier_periode (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL,
    annee_scolaire_id      uuid NOT NULL,
    calendrier_id          uuid NOT NULL,
    periode_id             uuid NOT NULL,
    type_periode_id        uuid NOT NULL,
    date_debut             date NOT NULL,
    date_fin               date NOT NULL,
    cloturee               boolean NOT NULL DEFAULT false,
    poids_moyenne_annuelle numeric(5,2) NOT NULL DEFAULT 1
                               CONSTRAINT calendrier_periode_poids_positif CHECK (poids_moyenne_annuelle > 0),
    CONSTRAINT calendrier_periode_dates_ordre CHECK (date_fin > date_debut),
    CONSTRAINT calendrier_periode_calendrier_fk FOREIGN KEY (calendrier_id, ecole_id, annee_scolaire_id)
        REFERENCES calendrier (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    -- Pas de semestre dans un calendrier trimestriel : le type est celui du calendrier et
    -- celui de la période.
    CONSTRAINT calendrier_periode_type_fk FOREIGN KEY (calendrier_id, type_periode_id)
        REFERENCES calendrier (id, type_periode_id) ON DELETE RESTRICT,
    CONSTRAINT calendrier_periode_periode_fk FOREIGN KEY (periode_id, type_periode_id)
        REFERENCES periode (id, type_periode_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('calendrier_periode');
-- Les périodes d'un calendrier ne se chevauchent pas (posée après deleted_at).
ALTER TABLE calendrier_periode ADD CONSTRAINT calendrier_periode_chevauchement EXCLUDE USING gist (
    calendrier_id WITH =, daterange(date_debut, date_fin, '[]') WITH &&) WHERE (deleted_at IS NULL);
CREATE UNIQUE INDEX calendrier_periode_unique ON calendrier_periode (calendrier_id, periode_id)
    WHERE deleted_at IS NULL;

-- Année ouverte, et période comprise dans ses dates, lues sur la ligne verrouillée.
CREATE FUNCTION calendrier_periode_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    a annee_scolaire%ROWTYPE;
BEGIN
    SELECT * INTO a FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF a.statut = 'cloturee' THEN
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date_debut < a.date_debut OR NEW.date_fin > a.date_fin THEN
        RAISE EXCEPTION 'PERIODE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER calendrier_periode_controle BEFORE INSERT OR UPDATE ON calendrier_periode
    FOR EACH ROW EXECUTE FUNCTION calendrier_periode_controler();

-- Programme : ce qui est enseigné à un niveau, cette année (D13, D154, D164) -----------
CREATE TABLE programme (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    cycle_id          uuid NOT NULL,
    niveau_id         uuid NOT NULL,
    -- Vide : toutes les séries du niveau (D13).
    serie_id          uuid,
    matiere_id        uuid NOT NULL REFERENCES matiere (id) ON DELETE RESTRICT,
    coefficient       numeric(5,2) NOT NULL CONSTRAINT programme_coefficient_positif CHECK (coefficient > 0),
    heures_semaine    numeric(5,2) NOT NULL DEFAULT 0
                          CONSTRAINT programme_heures_positives CHECK (heures_semaine >= 0),
    -- Type de salle exigé, pour l'emploi du temps (section 14 de la référence).
    type_salle        text CONSTRAINT programme_type_salle_valide CHECK (type_salle IN
                          ('ordinaire', 'informatique', 'laboratoire', 'sport', 'bibliotheque', 'autre')),
    CONSTRAINT programme_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT programme_niveau_fk FOREIGN KEY (niveau_id, cycle_id)
        REFERENCES niveau (id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT programme_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT,
    -- Série du niveau ; vide, la clé n'est pas vérifiée (= toutes les séries). Un niveau sans
    -- série ne peut donc recevoir qu'une ligne sans série.
    CONSTRAINT programme_serie_fk FOREIGN KEY (niveau_id, serie_id)
        REFERENCES niveau_serie (niveau_id, serie_id) ON DELETE RESTRICT,
    CONSTRAINT programme_id_niveau_unique UNIQUE (id, ecole_id, annee_scolaire_id, niveau_id)
);
SELECT outil_preparer_table('programme');
SELECT outil_proteger_annee('programme');
CREATE UNIQUE INDEX programme_matiere_unique ON programme
    (annee_scolaire_id, niveau_id, serie_id, matiere_id) NULLS NOT DISTINCT
    WHERE deleted_at IS NULL;

-- Classe : instance annuelle (D14, D16, D177) -----------------------------------------
CREATE TABLE classe (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    cycle_id          uuid NOT NULL,
    niveau_id         uuid NOT NULL,
    serie_id          uuid,
    nom               text NOT NULL CONSTRAINT classe_nom_non_vide CHECK (btrim(nom) <> ''),
    salle_id          uuid,
    titulaire_id      uuid,
    CONSTRAINT classe_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    -- Pas de classe sans le calendrier de son cycle : ni notes ni bulletins sinon.
    CONSTRAINT classe_calendrier_fk FOREIGN KEY (annee_scolaire_id, cycle_id)
        REFERENCES calendrier (annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT classe_niveau_fk FOREIGN KEY (niveau_id, cycle_id)
        REFERENCES niveau (id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT classe_serie_fk FOREIGN KEY (niveau_id, serie_id)
        REFERENCES niveau_serie (niveau_id, serie_id) ON DELETE RESTRICT,
    CONSTRAINT classe_salle_fk FOREIGN KEY (salle_id, ecole_id)
        REFERENCES salle (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT classe_titulaire_fk FOREIGN KEY (titulaire_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT classe_id_niveau_unique UNIQUE (id, ecole_id, annee_scolaire_id, niveau_id)
);
SELECT outil_preparer_table('classe');
SELECT outil_proteger_annee('classe');
CREATE UNIQUE INDEX classe_nom_unique ON classe (annee_scolaire_id, lower(nom))
    WHERE deleted_at IS NULL;

-- D16 : la classe d'un niveau à séries a toujours une série.
CREATE FUNCTION classe_controler_serie() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.serie_id IS NULL AND NEW.deleted_at IS NULL
       AND EXISTS (SELECT 1 FROM niveau_serie WHERE niveau_id = NEW.niveau_id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'SERIE_REQUISE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER classe_serie BEFORE INSERT OR UPDATE ON classe
    FOR EACH ROW EXECUTE FUNCTION classe_controler_serie();

-- Attribution : qui enseigne quelle matière dans quelle classe (D15) ------------------
CREATE TABLE attribution (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    niveau_id         uuid NOT NULL,
    classe_id         uuid NOT NULL,
    programme_id      uuid NOT NULL,
    enseignant_id     uuid NOT NULL,
    -- Même école, même année, même niveau des deux côtés.
    CONSTRAINT attribution_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id, niveau_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id, niveau_id) ON DELETE RESTRICT,
    CONSTRAINT attribution_programme_fk FOREIGN KEY (programme_id, ecole_id, annee_scolaire_id, niveau_id)
        REFERENCES programme (id, ecole_id, annee_scolaire_id, niveau_id) ON DELETE RESTRICT,
    CONSTRAINT attribution_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('attribution');
SELECT outil_proteger_annee('attribution');
-- Un seul enseignant par matière et par classe.
CREATE UNIQUE INDEX attribution_unique ON attribution (classe_id, programme_id)
    WHERE deleted_at IS NULL;

-- La ligne de programme vaut pour toutes les séries, ou pour celle de la classe.
CREATE FUNCTION attribution_controler_serie() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM programme p JOIN classe c ON c.id = NEW.classe_id
                WHERE p.id = NEW.programme_id
                  AND p.serie_id IS NOT NULL AND p.serie_id IS DISTINCT FROM c.serie_id) THEN
        RAISE EXCEPTION 'PROGRAMME_AUTRE_SERIE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER attribution_serie BEFORE INSERT OR UPDATE ON attribution
    FOR EACH ROW EXECUTE FUNCTION attribution_controler_serie();

-- L'année : déclencheur posé après la création de calendrier_periode, qu'il lit.
CREATE TRIGGER annee_scolaire_controle BEFORE UPDATE ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_controler();
