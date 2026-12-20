-- Tranche T2, sous-étape E2 : clôture de période, bulletins figés, distinctions, réouverture
-- d'une période classe par classe (D43, D44, D45, D46, D160 ; D-021).

-- Appréciation proposée d'après la mention (référentiel national, jamais imposée).
ALTER TABLE mention ADD COLUMN appreciation_proposee text;

-- Une période clôturée ne se « déclôture » pas, ne change pas de dates, ne se supprime pas.
-- Une correction passe par une réouverture pour une classe (D43).
CREATE FUNCTION calendrier_periode_garder_cloture() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.cloturee AND (NOT NEW.cloturee OR NEW.date_debut <> OLD.date_debut
                         OR NEW.date_fin <> OLD.date_fin OR NEW.deleted_at IS NOT NULL) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER calendrier_periode_cloture BEFORE UPDATE ON calendrier_periode
    FOR EACH ROW EXECUTE FUNCTION calendrier_periode_garder_cloture();

-- --- Réouverture ------------------------------------------------------------------------

CREATE TABLE reouverture_periode (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    cycle_id              uuid NOT NULL,
    calendrier_id         uuid NOT NULL,
    calendrier_periode_id uuid NOT NULL,
    classe_id             uuid NOT NULL,
    motif                 text NOT NULL CONSTRAINT reouverture_periode_motif_non_vide CHECK (btrim(motif) <> ''),
    ouverte_par           uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    ouverte_le            timestamptz NOT NULL DEFAULT now(),
    fermee_par            uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    fermee_le             timestamptz,
    CONSTRAINT reouverture_periode_fermeture_coherente CHECK ((fermee_par IS NULL) = (fermee_le IS NULL)),
    -- La classe est du cycle et de l'année du calendrier de la période.
    CONSTRAINT reouverture_periode_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id, cycle_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT reouverture_periode_calendrier_fk FOREIGN KEY (calendrier_id, annee_scolaire_id, cycle_id)
        REFERENCES calendrier (id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT reouverture_periode_periode_fk FOREIGN KEY (calendrier_periode_id, calendrier_id)
        REFERENCES calendrier_periode (id, calendrier_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('reouverture_periode');
SELECT outil_proteger_annee('reouverture_periode');
-- Une seule réouverture en cours par classe et période ; l'historique est gardé.
CREATE UNIQUE INDEX reouverture_periode_en_cours ON reouverture_periode (calendrier_periode_id, classe_id)
    WHERE fermee_le IS NULL AND deleted_at IS NULL;

-- Vrai si la période est fermée pour la classe : clôturée et sans réouverture en cours. La
-- période et la réouverture sont lues verrouillées en partage : une clôture, une réouverture
-- ou sa fermeture attend les saisies en cours.
CREATE FUNCTION outil_periode_fermee(periode uuid, classe uuid) RETURNS boolean
LANGUAGE plpgsql AS $$
BEGIN
    IF NOT (SELECT cloturee FROM calendrier_periode WHERE id = periode FOR SHARE) THEN
        RETURN false;
    END IF;
    RETURN NOT EXISTS (SELECT 1 FROM reouverture_periode
                        WHERE calendrier_periode_id = periode AND classe_id = classe
                          AND fermee_le IS NULL AND deleted_at IS NULL FOR SHARE);
END;
$$;

-- --- Bulletins --------------------------------------------------------------------------

CREATE TABLE bulletin (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    inscription_id        uuid NOT NULL,
    -- Classe et période copiées à la génération : le bulletin ne suit pas un déplacement.
    classe_id             uuid NOT NULL,
    cycle_id              uuid NOT NULL,
    calendrier_id         uuid NOT NULL,
    calendrier_periode_id uuid NOT NULL,
    statut                text NOT NULL DEFAULT 'valide'
                              CONSTRAINT bulletin_statut_valide CHECK (statut IN ('valide', 'annule')),
    base_notation         numeric(4,2) NOT NULL CONSTRAINT bulletin_base_positive CHECK (base_notation > 0),
    moyenne_generale      numeric(6,2),
    rang                  integer CONSTRAINT bulletin_rang_positif CHECK (rang >= 1),
    effectif_classe       integer NOT NULL CONSTRAINT bulletin_effectif_positif CHECK (effectif_classe >= 0),
    moyenne_classe        numeric(6,2),
    moyenne_max           numeric(6,2),
    moyenne_min           numeric(6,2),
    mention_id            uuid REFERENCES mention (id) ON DELETE RESTRICT,
    distinction           text CONSTRAINT bulletin_distinction_valide
                              CHECK (distinction IN ('encouragements', 'felicitations', 'tableau_honneur')),
    appreciation          text,
    date_generation       timestamptz NOT NULL DEFAULT now(),
    -- Un élève non classé n'a ni rang ni mention (D44).
    CONSTRAINT bulletin_classement_coherent CHECK (
        (moyenne_generale IS NULL) = (rang IS NULL) AND (moyenne_generale IS NOT NULL OR mention_id IS NULL)),
    CONSTRAINT bulletin_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT bulletin_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id, cycle_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT bulletin_calendrier_fk FOREIGN KEY (calendrier_id, annee_scolaire_id, cycle_id)
        REFERENCES calendrier (id, annee_scolaire_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT bulletin_periode_fk FOREIGN KEY (calendrier_periode_id, calendrier_id)
        REFERENCES calendrier_periode (id, calendrier_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('bulletin');
SELECT outil_proteger_annee('bulletin');
ALTER TABLE bulletin ADD CONSTRAINT bulletin_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id);
-- Un seul bulletin valide par élève et période ; les bulletins annulés restent (D43).
CREATE UNIQUE INDEX bulletin_valide_unique ON bulletin (inscription_id, calendrier_periode_id)
    WHERE statut = 'valide' AND deleted_at IS NULL;
CREATE INDEX bulletin_classe_periode ON bulletin (classe_id, calendrier_periode_id);

CREATE TABLE bulletin_ligne (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL,
    annee_scolaire_id      uuid NOT NULL,
    bulletin_id            uuid NOT NULL,
    matiere_id             uuid NOT NULL REFERENCES matiere (id) ON DELETE RESTRICT,
    programme_id           uuid REFERENCES programme (id) ON DELETE RESTRICT,
    libelle                text NOT NULL,
    coefficient            numeric(5,2) CONSTRAINT bulletin_ligne_coefficient_positif CHECK (coefficient > 0),
    moyenne                numeric(6,2),
    compte_dans_moyenne    boolean NOT NULL,
    rang_matiere           integer CONSTRAINT bulletin_ligne_rang_positif CHECK (rang_matiere >= 1),
    moyenne_classe_matiere numeric(6,2),
    enseignant_nom         text,
    appreciation           text,
    CONSTRAINT bulletin_ligne_classement_coherent CHECK (
        (moyenne IS NULL) = (rang_matiere IS NULL) AND (moyenne IS NOT NULL OR NOT compte_dans_moyenne)),
    CONSTRAINT bulletin_ligne_bulletin_fk FOREIGN KEY (bulletin_id, ecole_id, annee_scolaire_id)
        REFERENCES bulletin (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('bulletin_ligne');
SELECT outil_proteger_annee('bulletin_ligne');
CREATE UNIQUE INDEX bulletin_ligne_unique ON bulletin_ligne (bulletin_id, matiere_id) WHERE deleted_at IS NULL;

-- Un bulletin naît d'une période fermée pour sa classe ; ensuite seules ses appréciations, la
-- copie de la distinction et le passage à « annulé » changent ; un bulletin annulé ne change
-- plus (D43).
CREATE FUNCTION bulletin_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.statut <> 'valide' OR NOT outil_periode_fermee(NEW.calendrier_periode_id, NEW.classe_id) THEN
            RAISE EXCEPTION 'PERIODE_NON_CLOTUREE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.statut = 'annule' THEN
        RAISE EXCEPTION 'BULLETIN_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.inscription_id, NEW.classe_id, NEW.cycle_id, NEW.calendrier_id, NEW.calendrier_periode_id,
        NEW.base_notation, NEW.moyenne_generale, NEW.rang, NEW.effectif_classe, NEW.moyenne_classe,
        NEW.moyenne_max, NEW.moyenne_min, NEW.mention_id, NEW.date_generation, NEW.deleted_at)
       IS DISTINCT FROM
       (OLD.inscription_id, OLD.classe_id, OLD.cycle_id, OLD.calendrier_id, OLD.calendrier_periode_id,
        OLD.base_notation, OLD.moyenne_generale, OLD.rang, OLD.effectif_classe, OLD.moyenne_classe,
        OLD.moyenne_max, OLD.moyenne_min, OLD.mention_id, OLD.date_generation, OLD.deleted_at) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER bulletin_controle BEFORE INSERT OR UPDATE ON bulletin
    FOR EACH ROW EXECUTE FUNCTION bulletin_controler();

CREATE FUNCTION bulletin_ligne_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (SELECT statut FROM bulletin WHERE id = NEW.bulletin_id FOR SHARE) = 'annule' THEN
        RAISE EXCEPTION 'BULLETIN_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE'
       AND (NEW.bulletin_id, NEW.matiere_id, NEW.programme_id, NEW.libelle, NEW.coefficient, NEW.moyenne,
            NEW.compte_dans_moyenne, NEW.rang_matiere, NEW.moyenne_classe_matiere, NEW.enseignant_nom,
            NEW.deleted_at)
           IS DISTINCT FROM
           (OLD.bulletin_id, OLD.matiere_id, OLD.programme_id, OLD.libelle, OLD.coefficient, OLD.moyenne,
            OLD.compte_dans_moyenne, OLD.rang_matiere, OLD.moyenne_classe_matiere, OLD.enseignant_nom,
            OLD.deleted_at) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER bulletin_ligne_controle BEFORE INSERT OR UPDATE ON bulletin_ligne
    FOR EACH ROW EXECUTE FUNCTION bulletin_ligne_controler();

-- Une réouverture : période clôturée, bulletins valides de la classe déjà annulés ; une
-- réouverture fermée ne change plus.
CREATE FUNCTION reouverture_periode_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NOT (SELECT cloturee FROM calendrier_periode WHERE id = NEW.calendrier_periode_id FOR SHARE) THEN
            RAISE EXCEPTION 'PERIODE_NON_CLOTUREE' USING ERRCODE = 'P0001';
        END IF;
        IF EXISTS (SELECT 1 FROM bulletin WHERE classe_id = NEW.classe_id
                     AND calendrier_periode_id = NEW.calendrier_periode_id
                     AND statut = 'valide' AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'BULLETINS_NON_ANNULES' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.fermee_le IS NOT NULL
       AND (NEW.fermee_le, NEW.fermee_par, NEW.motif, NEW.classe_id, NEW.calendrier_periode_id, NEW.deleted_at)
           IS DISTINCT FROM
           (OLD.fermee_le, OLD.fermee_par, OLD.motif, OLD.classe_id, OLD.calendrier_periode_id, OLD.deleted_at) THEN
        RAISE EXCEPTION 'REOUVERTURE_FERMEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER reouverture_periode_controle BEFORE INSERT OR UPDATE ON reouverture_periode
    FOR EACH ROW EXECUTE FUNCTION reouverture_periode_controler();

-- --- Distinctions (D160) ----------------------------------------------------------------

CREATE TABLE distinction (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    inscription_id        uuid NOT NULL,
    calendrier_id         uuid NOT NULL,
    calendrier_periode_id uuid NOT NULL,
    type                  text NOT NULL CONSTRAINT distinction_type_valide
                              CHECK (type IN ('encouragements', 'felicitations', 'tableau_honneur')),
    motif                 text,
    accordee_par          uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT distinction_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT distinction_calendrier_fk FOREIGN KEY (calendrier_id, ecole_id, annee_scolaire_id)
        REFERENCES calendrier (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT distinction_periode_fk FOREIGN KEY (calendrier_periode_id, calendrier_id)
        REFERENCES calendrier_periode (id, calendrier_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('distinction');
SELECT outil_proteger_annee('distinction');
CREATE UNIQUE INDEX distinction_unique ON distinction (inscription_id, calendrier_periode_id)
    WHERE deleted_at IS NULL;

-- L'élève distingué est réparti dans une classe du cycle de la période.
CREATE FUNCTION distinction_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NULL AND NOT EXISTS (
           SELECT 1 FROM inscription i
             JOIN classe c ON c.id = i.classe_id
             JOIN calendrier k ON k.id = NEW.calendrier_id
            WHERE i.id = NEW.inscription_id AND c.cycle_id = k.cycle_id) THEN
        RAISE EXCEPTION 'DISTINCTION_HORS_CLASSE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER distinction_controle BEFORE INSERT OR UPDATE ON distinction
    FOR EACH ROW EXECUTE FUNCTION distinction_controler();

-- --- Saisie permise pendant une réouverture ---------------------------------------------

CREATE OR REPLACE FUNCTION evaluation_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    p calendrier_periode%ROWTYPE;
BEGIN
    IF outil_periode_fermee(NEW.calendrier_periode_id, NEW.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO p FROM calendrier_periode WHERE id = NEW.calendrier_periode_id;
    IF NEW.deleted_at IS NOT NULL THEN
        IF TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM note WHERE evaluation_id = NEW.id AND deleted_at IS NULL) THEN
            RAISE EXCEPTION 'EVALUATION_NOTEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.date < p.date_debut OR NEW.date > p.date_fin THEN
        RAISE EXCEPTION 'EVALUATION_HORS_PERIODE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.compte_dans_moyenne
       AND NOT EXISTS (SELECT 1 FROM ponderation
                        WHERE calendrier_id = NEW.calendrier_id
                          AND type_evaluation_id = NEW.type_evaluation_id
                          AND deleted_at IS NULL FOR SHARE) THEN
        RAISE EXCEPTION 'TYPE_NON_PONDERE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.note_sur < OLD.note_sur
       AND EXISTS (SELECT 1 FROM note WHERE evaluation_id = NEW.id AND deleted_at IS NULL
                     AND valeur > NEW.note_sur) THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION note_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    e evaluation%ROWTYPE;
    i inscription%ROWTYPE;
BEGIN
    SELECT * INTO e FROM evaluation WHERE id = NEW.evaluation_id FOR SHARE;
    IF outil_periode_fermee(e.calendrier_periode_id, e.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    IF e.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'EVALUATION_SUPPRIMEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'absent_justifie' THEN
        RAISE EXCEPTION 'JUSTIFICATION_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'dispense' THEN
        RAISE EXCEPTION 'DISPENSE_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.valeur > e.note_sur THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.classe_id IS DISTINCT FROM NEW.classe_id OR i.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'ELEVE_AUTRE_CLASSE' USING ERRCODE = 'P0001';
    END IF;
    IF e.date < i.date_entree OR e.date > i.date_sortie THEN
        RAISE EXCEPTION 'NOTE_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
