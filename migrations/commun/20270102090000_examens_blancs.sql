-- Examens blancs (M11a ; section 15 de la référence, D109, D110 ; D-047). Une session par
-- niveau (et série), liée à une période ; des épreuves ; au lancement, une évaluation par
-- classe et par épreuve (pas de double saisie) ; à la publication, des résultats figés.

CREATE TABLE session_examen_blanc (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    libelle               text NOT NULL
        CONSTRAINT session_examen_blanc_libelle_non_vide CHECK (btrim(libelle) <> ''),
    niveau_id             uuid NOT NULL REFERENCES niveau (id) ON DELETE RESTRICT,
    serie_id              uuid REFERENCES serie (id) ON DELETE RESTRICT,
    calendrier_periode_id uuid NOT NULL REFERENCES calendrier_periode (id) ON DELETE RESTRICT,
    compte_dans_moyennes  boolean NOT NULL DEFAULT true,
    date_debut            date NOT NULL,
    date_fin              date NOT NULL,
    statut                text NOT NULL DEFAULT 'preparation'
        CONSTRAINT session_examen_blanc_statut_valide
            CHECK (statut IN ('preparation', 'en_cours', 'publiee')),
    CONSTRAINT session_examen_blanc_dates_ordre CHECK (date_debut <= date_fin),
    CONSTRAINT session_examen_blanc_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT session_examen_blanc_serie_fk FOREIGN KEY (niveau_id, serie_id)
        REFERENCES niveau_serie (niveau_id, serie_id) ON DELETE RESTRICT,
    CONSTRAINT session_examen_blanc_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('session_examen_blanc');
SELECT outil_proteger_annee('session_examen_blanc');
CREATE UNIQUE INDEX session_examen_blanc_libelle_unique
    ON session_examen_blanc (annee_scolaire_id, lower(btrim(libelle))) WHERE deleted_at IS NULL;

-- La série si le niveau en a (D16) ; la période de l'année et du cycle du niveau, les dates
-- dedans ; le niveau, la période et les dates ne changent plus une fois la session lancée ;
-- les statuts vont dans l'ordre (republier après une correction : publiée → en cours).
CREATE FUNCTION session_examen_blanc_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    p record;
BEGIN
    IF NEW.serie_id IS NULL
       AND EXISTS (SELECT 1 FROM niveau_serie WHERE niveau_id = NEW.niveau_id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'SERIE_REQUISE' USING ERRCODE = 'P0001';
    END IF;
    SELECT cp.date_debut, cp.date_fin, k.annee_scolaire_id, k.cycle_id INTO p
      FROM calendrier_periode cp JOIN calendrier k ON k.id = cp.calendrier_id
     WHERE cp.id = NEW.calendrier_periode_id;
    IF p.annee_scolaire_id <> NEW.annee_scolaire_id
       OR p.cycle_id <> (SELECT cycle_id FROM niveau WHERE id = NEW.niveau_id) THEN
        RAISE EXCEPTION 'SESSION_AUTRE_CYCLE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date_debut < p.date_debut OR NEW.date_fin > p.date_fin THEN
        RAISE EXCEPTION 'SESSION_HORS_PERIODE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF OLD.statut <> 'preparation'
           AND (NEW.niveau_id, NEW.serie_id, NEW.calendrier_periode_id, NEW.date_debut,
                NEW.date_fin, NEW.compte_dans_moyennes, NEW.deleted_at)
               IS DISTINCT FROM
               (OLD.niveau_id, OLD.serie_id, OLD.calendrier_periode_id, OLD.date_debut,
                OLD.date_fin, OLD.compte_dans_moyennes, OLD.deleted_at) THEN
            RAISE EXCEPTION 'SESSION_LANCEE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.statut <> OLD.statut
           AND (OLD.statut, NEW.statut) NOT IN (('preparation', 'en_cours'),
                                                ('en_cours', 'publiee'),
                                                ('publiee', 'en_cours')) THEN
            RAISE EXCEPTION 'SESSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
        END IF;
    ELSIF NEW.statut <> 'preparation' THEN
        RAISE EXCEPTION 'SESSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER session_examen_blanc_controle BEFORE INSERT OR UPDATE ON session_examen_blanc
    FOR EACH ROW EXECUTE FUNCTION session_examen_blanc_controler();

CREATE TABLE epreuve_examen_blanc (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    session_id        uuid NOT NULL,
    matiere_id        uuid NOT NULL REFERENCES matiere (id) ON DELETE RESTRICT,
    coefficient       numeric(5,2) NOT NULL
        CONSTRAINT epreuve_examen_blanc_coefficient_positif CHECK (coefficient > 0),
    date              date NOT NULL,
    heure_debut       time,
    heure_fin         time,
    note_sur          numeric(5,2) NOT NULL
        CONSTRAINT epreuve_examen_blanc_note_sur_positive CHECK (note_sur > 0),
    correcteur_id     uuid,
    CONSTRAINT epreuve_examen_blanc_heures_ordre
        CHECK (heure_debut IS NULL OR heure_fin IS NULL OR heure_debut < heure_fin),
    CONSTRAINT epreuve_examen_blanc_session_fk FOREIGN KEY (session_id, ecole_id)
        REFERENCES session_examen_blanc (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT epreuve_examen_blanc_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT epreuve_examen_blanc_correcteur_fk FOREIGN KEY (correcteur_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT epreuve_examen_blanc_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('epreuve_examen_blanc');
SELECT outil_proteger_annee('epreuve_examen_blanc');
CREATE UNIQUE INDEX epreuve_examen_blanc_matiere_unique
    ON epreuve_examen_blanc (session_id, matiere_id) WHERE deleted_at IS NULL;

-- Une épreuve se pose, se change ou se retire tant que la session est en préparation ; sa
-- date est dans la session ; sa matière au programme du niveau (et de la série).
CREATE FUNCTION epreuve_examen_blanc_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s record;
BEGIN
    SELECT statut, date_debut, date_fin, niveau_id, serie_id, annee_scolaire_id INTO s
      FROM session_examen_blanc WHERE id = NEW.session_id FOR SHARE;
    IF s.statut <> 'preparation' THEN
        RAISE EXCEPTION 'SESSION_LANCEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date < s.date_debut OR NEW.date > s.date_fin THEN
        RAISE EXCEPTION 'EPREUVE_HORS_SESSION' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NULL AND NOT EXISTS (
        SELECT 1 FROM programme g
         WHERE g.annee_scolaire_id = s.annee_scolaire_id AND g.niveau_id = s.niveau_id
           AND g.matiere_id = NEW.matiere_id AND g.deleted_at IS NULL
           AND (g.serie_id IS NULL OR g.serie_id IS NOT DISTINCT FROM s.serie_id)) THEN
        RAISE EXCEPTION 'EPREUVE_HORS_PROGRAMME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER epreuve_examen_blanc_controle BEFORE INSERT OR UPDATE ON epreuve_examen_blanc
    FOR EACH ROW EXECUTE FUNCTION epreuve_examen_blanc_controler();

-- L'évaluation née d'une épreuve, dans chaque classe : une seule par épreuve et par classe.
ALTER TABLE evaluation ADD COLUMN epreuve_examen_blanc_id uuid,
    ADD CONSTRAINT evaluation_epreuve_fk FOREIGN KEY (epreuve_examen_blanc_id, ecole_id)
        REFERENCES epreuve_examen_blanc (id, ecole_id) ON DELETE RESTRICT;
CREATE UNIQUE INDEX evaluation_epreuve_classe_unique ON evaluation (epreuve_examen_blanc_id, classe_id)
    WHERE epreuve_examen_blanc_id IS NOT NULL AND deleted_at IS NULL;

CREATE TABLE resultat_examen_blanc (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    session_id        uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    moyenne           numeric(5,2),
    base_notation     numeric(5,2) NOT NULL
        CONSTRAINT resultat_examen_blanc_base_positive CHECK (base_notation > 0),
    rang              integer CONSTRAINT resultat_examen_blanc_rang_positif CHECK (rang > 0),
    mention_id        uuid REFERENCES mention (id) ON DELETE RESTRICT,
    statut            text NOT NULL DEFAULT 'valide'
        CONSTRAINT resultat_examen_blanc_statut_valide CHECK (statut IN ('valide', 'annule')),
    date_generation   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT resultat_examen_blanc_session_fk FOREIGN KEY (session_id, ecole_id)
        REFERENCES session_examen_blanc (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT resultat_examen_blanc_inscription_fk FOREIGN KEY (inscription_id, ecole_id)
        REFERENCES inscription (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT resultat_examen_blanc_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT resultat_examen_blanc_rang_sans_moyenne CHECK (rang IS NULL OR moyenne IS NOT NULL)
);
SELECT outil_preparer_table('resultat_examen_blanc');
SELECT outil_proteger_annee('resultat_examen_blanc');
CREATE UNIQUE INDEX resultat_examen_blanc_unique ON resultat_examen_blanc (session_id, inscription_id)
    WHERE statut = 'valide' AND deleted_at IS NULL;

-- Figé : seule l'annulation (valide → annulé) est permise ; l'ancien résultat reste.
CREATE FUNCTION resultat_examen_blanc_figer() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.session_id, NEW.inscription_id, NEW.moyenne, NEW.base_notation, NEW.rang,
        NEW.mention_id, NEW.date_generation, NEW.deleted_at)
       IS DISTINCT FROM
       (OLD.session_id, OLD.inscription_id, OLD.moyenne, OLD.base_notation, OLD.rang,
        OLD.mention_id, OLD.date_generation, OLD.deleted_at)
       OR (NEW.statut <> OLD.statut AND (OLD.statut, NEW.statut) <> ('valide', 'annule')) THEN
        RAISE EXCEPTION 'RESULTAT_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER resultat_examen_blanc_fige BEFORE UPDATE ON resultat_examen_blanc
    FOR EACH ROW EXECUTE FUNCTION resultat_examen_blanc_figer();

-- L'évaluation d'une épreuve suit sa session : ni changée ni supprimée à la main.
CREATE FUNCTION evaluation_garder_examen_blanc() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.epreuve_examen_blanc_id IS NOT NULL
       AND (NEW.libelle, NEW.date, NEW.note_sur, NEW.compte_dans_moyenne, NEW.attribution_id,
            NEW.enseignant_id, NEW.epreuve_examen_blanc_id, NEW.deleted_at)
           IS DISTINCT FROM
           (OLD.libelle, OLD.date, OLD.note_sur, OLD.compte_dans_moyenne, OLD.attribution_id,
            OLD.enseignant_id, OLD.epreuve_examen_blanc_id, OLD.deleted_at) THEN
        RAISE EXCEPTION 'EVALUATION_D_EXAMEN_BLANC' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER evaluation_examen_blanc BEFORE UPDATE ON evaluation
    FOR EACH ROW EXECUTE FUNCTION evaluation_garder_examen_blanc();
