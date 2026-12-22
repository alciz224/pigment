-- T7 D1 — discipline (DATA_MODEL.md § Discipline ; référence section 16, D112 à D117,
-- D120, D122 à D124 ; D-042). Types de faute et de sanction propres à l'école, incidents et
-- élèves impliqués, conseil de discipline, sanctions jamais effacées.

-- D113 : types de faute de l'école, classés dans des catégories communes et par gravité.
CREATE TABLE type_faute (
    id        uuid PRIMARY KEY,
    ecole_id  uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    code      text NOT NULL CONSTRAINT type_faute_code_format CHECK (code ~ '^[A-Z0-9_]{1,20}$'),
    libelle   text NOT NULL CONSTRAINT type_faute_libelle_non_vide CHECK (btrim(libelle) <> ''),
    categorie text NOT NULL CONSTRAINT type_faute_categorie_valide CHECK (categorie IN
                  ('retard', 'absence', 'comportement', 'tricherie', 'violence', 'degradation', 'autre')),
    gravite   text NOT NULL CONSTRAINT type_faute_gravite_valide
                  CHECK (gravite IN ('legere', 'moyenne', 'grave')),
    actif     boolean NOT NULL DEFAULT true,
    CONSTRAINT type_faute_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('type_faute');
CREATE UNIQUE INDEX type_faute_code_unique ON type_faute (ecole_id, code) WHERE deleted_at IS NULL;

-- D115 : types de sanction de l'école, chacun d'une nature commune qui fixe son niveau. Les
-- châtiments corporels ne sont pas une nature (D112) : ils ne peuvent pas être enregistrés.
CREATE TABLE type_sanction (
    id              uuid PRIMARY KEY,
    ecole_id        uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    code            text NOT NULL CONSTRAINT type_sanction_code_format CHECK (code ~ '^[A-Z0-9_]{1,20}$'),
    libelle         text NOT NULL CONSTRAINT type_sanction_libelle_non_vide CHECK (btrim(libelle) <> ''),
    nature          text NOT NULL CONSTRAINT type_sanction_nature_valide CHECK (nature IN
                        ('avertissement_oral', 'avertissement_ecrit', 'retenue', 'travail_educatif',
                         'exclusion_cours', 'blame', 'exclusion_temporaire', 'exclusion_definitive')),
    -- Jours de cours au plus, pour une exclusion temporaire seulement.
    duree_max_jours smallint,
    visible_portail boolean NOT NULL,
    actif           boolean NOT NULL DEFAULT true,
    CONSTRAINT type_sanction_duree_coherente CHECK (
        duree_max_jours IS NULL OR (nature = 'exclusion_temporaire' AND duree_max_jours > 0)),
    CONSTRAINT type_sanction_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('type_sanction');
CREATE UNIQUE INDEX type_sanction_code_unique ON type_sanction (ecole_id, code) WHERE deleted_at IS NULL;

-- D114 : un incident, signalé ; sa description reste interne à l'école.
CREATE TABLE incident (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    type_faute_id     uuid NOT NULL,
    date              date NOT NULL,
    heure             time,
    lieu              text CONSTRAINT incident_lieu_valide CHECK (length(lieu) <= 200),
    description       text NOT NULL CONSTRAINT incident_description_non_vide
                          CHECK (btrim(description) <> '' AND length(description) <= 4000),
    signale_par       uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    statut            text NOT NULL DEFAULT 'signale' CONSTRAINT incident_statut_valide
                          CHECK (statut IN ('signale', 'traite', 'classe_sans_suite')),
    CONSTRAINT incident_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id),
    CONSTRAINT incident_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT incident_type_faute_fk FOREIGN KEY (type_faute_id, ecole_id)
        REFERENCES type_faute (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('incident');
SELECT outil_proteger_annee('incident');
CREATE INDEX incident_annee ON incident (annee_scolaire_id, date) WHERE deleted_at IS NULL;

CREATE FUNCTION incident_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM annee_scolaire a WHERE a.id = NEW.annee_scolaire_id
                      AND NEW.date BETWEEN a.date_debut AND a.date_fin) THEN
        RAISE EXCEPTION 'INCIDENT_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER incident_controle BEFORE INSERT OR UPDATE OF date, annee_scolaire_id ON incident
    FOR EACH ROW EXECUTE FUNCTION incident_controler();

-- D114 : les élèves impliqués ; seul un auteur peut être sanctionné pour l'incident.
CREATE TABLE implication (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    incident_id       uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    role              text NOT NULL CONSTRAINT implication_role_valide
                          CHECK (role IN ('auteur', 'victime', 'temoin')),
    commentaire       text CONSTRAINT implication_commentaire_valide CHECK (length(commentaire) <= 1000),
    CONSTRAINT implication_incident_fk FOREIGN KEY (incident_id, ecole_id, annee_scolaire_id)
        REFERENCES incident (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT implication_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('implication');
SELECT outil_proteger_annee('implication');
CREATE UNIQUE INDEX implication_unique ON implication (incident_id, inscription_id)
    WHERE deleted_at IS NULL;
CREATE INDEX implication_inscription ON implication (inscription_id) WHERE deleted_at IS NULL;

-- D117 : le conseil de discipline, tuteur convoqué et élève entendu ; il propose, une
-- personne habilitée prononce ensuite.
CREATE TABLE conseil_discipline (
    id                       uuid PRIMARY KEY,
    ecole_id                 uuid NOT NULL,
    annee_scolaire_id        uuid NOT NULL,
    inscription_id           uuid NOT NULL,
    incident_id              uuid,
    date                     date NOT NULL,
    membres                  text NOT NULL CONSTRAINT conseil_discipline_membres_non_vide
                                 CHECK (btrim(membres) <> '' AND length(membres) <= 1000),
    tuteur_convoque_le       timestamptz NOT NULL,
    tuteur_present           boolean NOT NULL,
    eleve_entendu            boolean NOT NULL,
    avis                     text NOT NULL CONSTRAINT conseil_discipline_avis_non_vide
                                 CHECK (btrim(avis) <> '' AND length(avis) <= 4000),
    type_sanction_propose_id uuid,
    preside_par              uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    -- [HYPOTHÈSE] Convoqué au moins la veille : le tuteur a le temps de venir.
    CONSTRAINT conseil_discipline_convocation_avant
        CHECK ((tuteur_convoque_le AT TIME ZONE 'UTC')::date < date),
    CONSTRAINT conseil_discipline_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id),
    CONSTRAINT conseil_discipline_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT conseil_discipline_incident_fk FOREIGN KEY (incident_id, ecole_id, annee_scolaire_id)
        REFERENCES incident (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT conseil_discipline_type_fk FOREIGN KEY (type_sanction_propose_id, ecole_id)
        REFERENCES type_sanction (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('conseil_discipline');
SELECT outil_proteger_annee('conseil_discipline');
CREATE INDEX conseil_discipline_inscription ON conseil_discipline (inscription_id) WHERE deleted_at IS NULL;

-- D115 à D117, D122 : la sanction. Jamais effacée ; une erreur ou un recours l'annule avec
-- un motif. « Exécutée » se lit à ses dates [ADAPTATION] : rien ne la change en silence.
CREATE TABLE sanction (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    inscription_id        uuid NOT NULL,
    incident_id           uuid,
    type_sanction_id      uuid NOT NULL,
    -- Montré à la famille si le type est visible sur le portail.
    motif                 text NOT NULL CONSTRAINT sanction_motif_non_vide
                              CHECK (btrim(motif) <> '' AND length(motif) <= 1000),
    date_decision         date NOT NULL,
    date_debut            date,
    date_fin              date,
    decidee_par           uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    tuteur_informe_le     timestamptz,
    moyen_information     text CONSTRAINT sanction_moyen_information_valide CHECK (moyen_information IN
                              ('convocation', 'appel', 'courrier', 'portail', 'autre')),
    conseil_discipline_id uuid,
    statut                text NOT NULL DEFAULT 'prononcee' CONSTRAINT sanction_statut_valide
                              CHECK (statut IN ('prononcee', 'annulee')),
    motif_annulation      text CONSTRAINT sanction_motif_annulation_valide
                              CHECK (length(motif_annulation) <= 1000),
    annulee_par           uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    annulee_le            timestamptz,
    CONSTRAINT sanction_dates_coherentes CHECK (
        (date_debut IS NULL) = (date_fin IS NULL)
        AND (date_debut IS NULL OR (date_fin >= date_debut AND date_debut >= date_decision))),
    CONSTRAINT sanction_information_coherente CHECK (
        (tuteur_informe_le IS NULL) = (moyen_information IS NULL)
        AND (tuteur_informe_le IS NULL OR date_debut IS NULL
             OR (tuteur_informe_le AT TIME ZONE 'UTC')::date <= date_debut)),
    CONSTRAINT sanction_annulation_coherente CHECK (
        (statut = 'annulee') = (motif_annulation IS NOT NULL AND btrim(motif_annulation) <> '')
        AND (statut = 'annulee') = (annulee_par IS NOT NULL)
        AND (statut = 'annulee') = (annulee_le IS NOT NULL)),
    CONSTRAINT sanction_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id),
    CONSTRAINT sanction_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT sanction_incident_fk FOREIGN KEY (incident_id, ecole_id, annee_scolaire_id)
        REFERENCES incident (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT sanction_type_fk FOREIGN KEY (type_sanction_id, ecole_id)
        REFERENCES type_sanction (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT sanction_conseil_fk FOREIGN KEY (conseil_discipline_id, ecole_id, annee_scolaire_id)
        REFERENCES conseil_discipline (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('sanction');
SELECT outil_proteger_annee('sanction');
CREATE INDEX sanction_inscription ON sanction (inscription_id, date_debut) WHERE deleted_at IS NULL;

-- Les jours de cours d'une classe entre deux dates (jours de repos et jours sans cours ôtés).
CREATE FUNCTION jours_de_cours(classe uuid, du date, au date) RETURNS integer
LANGUAGE sql STABLE AS $$
    SELECT count(*)::integer FROM generate_series(du, au, interval '1 day') AS j(jour)
     WHERE pas_de_cours(classe, j.jour::date, 'journee') IS NULL
$$;

-- Ce que la nature du type exige, vérifié par la base (D115 à D117).
CREATE FUNCTION sanction_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    t type_sanction%ROWTYPE;
    classe uuid;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL THEN
            RAISE EXCEPTION 'SANCTION_JAMAIS_EFFACEE' USING ERRCODE = 'P0001';
        END IF;
        IF OLD.statut = 'annulee' THEN
            RAISE EXCEPTION 'SANCTION_ANNULEE_FIGEE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    SELECT * INTO t FROM type_sanction WHERE id = NEW.type_sanction_id;
    IF t.nature IN ('retenue', 'travail_educatif', 'exclusion_cours', 'exclusion_temporaire',
                    'exclusion_definitive') AND NEW.date_debut IS NULL THEN
        RAISE EXCEPTION 'SANCTION_DATES_REQUISES' USING ERRCODE = 'P0001';
    END IF;
    IF t.nature = 'exclusion_definitive' AND NEW.conseil_discipline_id IS NULL THEN
        RAISE EXCEPTION 'CONSEIL_REQUIS' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.conseil_discipline_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM conseil_discipline c
         WHERE c.id = NEW.conseil_discipline_id AND c.deleted_at IS NULL
           AND c.inscription_id IN (SELECT inscriptions_de_la_chaine(NEW.inscription_id))
           AND c.date <= NEW.date_decision) THEN
        RAISE EXCEPTION 'CONSEIL_AUTRE_ELEVE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.incident_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM implication i
         WHERE i.incident_id = NEW.incident_id AND i.role = 'auteur' AND i.deleted_at IS NULL
           AND i.inscription_id IN (SELECT inscriptions_de_la_chaine(NEW.inscription_id))) THEN
        RAISE EXCEPTION 'SANCTION_SANS_AUTEUR' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date_debut IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM annee_scolaire a WHERE a.id = NEW.annee_scolaire_id
           AND NEW.date_debut >= a.date_debut AND NEW.date_fin <= a.date_fin) THEN
        RAISE EXCEPTION 'SANCTION_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    IF t.nature = 'exclusion_temporaire' AND t.duree_max_jours IS NOT NULL
       AND (TG_OP = 'INSERT' OR NEW.date_debut IS DISTINCT FROM OLD.date_debut
            OR NEW.date_fin IS DISTINCT FROM OLD.date_fin) THEN
        SELECT classe_id INTO classe FROM inscription WHERE id = NEW.inscription_id;
        IF jours_de_cours(classe, NEW.date_debut, NEW.date_fin) > t.duree_max_jours THEN
            RAISE EXCEPTION 'EXCLUSION_TROP_LONGUE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER sanction_controle BEFORE INSERT OR UPDATE ON sanction
    FOR EACH ROW EXECUTE FUNCTION sanction_controler();

-- L'élève exclu temporairement ce jour-là (sanction non annulée) : aucune absence n'est
-- enregistrée pour lui (D122).
CREATE FUNCTION exclu_ce_jour_la(inscription uuid, jour date) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT 1 FROM sanction s JOIN type_sanction t ON t.id = s.type_sanction_id
                    WHERE s.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
                      AND t.nature = 'exclusion_temporaire' AND s.statut = 'prononcee'
                      AND s.deleted_at IS NULL AND jour BETWEEN s.date_debut AND s.date_fin)
$$;

CREATE FUNCTION absence_hors_exclusion() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    -- En partage : une sanction en cours d'écriture sur cet élève (verrou exclusif) passe
    -- d'abord, puis l'exclusion est relue.
    PERFORM 1 FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF exclu_ce_jour_la(NEW.inscription_id, NEW.date) THEN
        RAISE EXCEPTION 'ELEVE_EXCLU' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER absence_hors_exclusion BEFORE INSERT OR UPDATE OF date, inscription_id, deleted_at
    ON absence FOR EACH ROW EXECUTE FUNCTION absence_hors_exclusion();

-- Le recours du portail désigne une vraie sanction de la même école et de la même année.
ALTER TABLE demande_portail ADD CONSTRAINT demande_portail_sanction_fk
    FOREIGN KEY (sanction_id, ecole_id, annee_scolaire_id)
    REFERENCES sanction (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT;
