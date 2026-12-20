-- Tranche T1 — Scolarité (DATA_MODEL.md § 5 ; référence section 8).
-- D17, D19, D20, D21, D22, D23, D24, D25, D75, D85, D86, D87, D88, D96, D97, D146.
--
-- L'élève est global (pas d'ecole_id) ; une école ne le voit qu'à travers ses inscriptions.
-- Le matricule et le tuteur sont propres à une école ; l'inscription et la tutelle, à une
-- école et à une année. Tenu par la base :
--   * une seule inscription en cours par élève et par année dans une école ;
--   * un départ a toujours une date, une inscription en cours jamais ;
--   * la classe est de la même école, de la même année, du même niveau et de la même série ;
--   * dates d'entrée et de sortie dans l'année ; aucune écriture dans une année clôturée ;
--   * un tuteur une fois par inscription, au plus un contact principal.

-- Cible de la clé qui recopie l'année dans l'inscription.
ALTER TABLE annee_scolaire
    ADD CONSTRAINT annee_scolaire_id_ecole_annee_unique UNIQUE (id, ecole_id, annee_id);

-- Élève : identité durable, commune à la plateforme (D17, D20) ------------------------
CREATE TABLE eleve (
    id                 uuid PRIMARY KEY,
    matricule_national text CONSTRAINT eleve_matricule_national_non_vide
                           CHECK (matricule_national IS NULL OR btrim(matricule_national) <> ''),
    nom                text NOT NULL CONSTRAINT eleve_nom_non_vide CHECK (btrim(nom) <> ''),
    prenom             text NOT NULL CONSTRAINT eleve_prenom_non_vide CHECK (btrim(prenom) <> ''),
    -- Nom et prénom sans accents ni majuscules, calculés par le cœur (unaccent n'est pas immuable).
    nom_recherche      text NOT NULL CONSTRAINT eleve_nom_recherche_non_vide CHECK (btrim(nom_recherche) <> ''),
    sexe               text NOT NULL CONSTRAINT eleve_sexe_valide CHECK (sexe IN ('M', 'F')),
    -- Facultative : un enfant sans acte de naissance s'inscrit quand même.
    date_naissance     date CONSTRAINT eleve_date_naissance_plausible
                           CHECK (date_naissance IS NULL OR date_naissance > DATE '1950-01-01'),
    lieu_naissance     text,
    nom_pere           text,
    nom_mere           text,
    utilisateur_id     uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    fusionnee_dans_id  uuid REFERENCES eleve (id) ON DELETE RESTRICT,
    CONSTRAINT eleve_fusion_distincte CHECK (fusionnee_dans_id <> id)
);
SELECT outil_preparer_table('eleve');
CREATE UNIQUE INDEX eleve_matricule_national_unique ON eleve (matricule_national)
    WHERE matricule_national IS NOT NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX eleve_utilisateur_unique ON eleve (utilisateur_id)
    WHERE utilisateur_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX eleve_nom_recherche_trgm ON eleve USING gin (nom_recherche gin_trgm_ops);

-- Matricule d'école : un par élève et par école, jamais réutilisé (D85, D86) ----------
CREATE TABLE matricule_ecole (
    id        uuid PRIMARY KEY,
    ecole_id  uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    eleve_id  uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    matricule text NOT NULL CONSTRAINT matricule_ecole_matricule_non_vide CHECK (btrim(matricule) <> '')
);
SELECT outil_preparer_table('matricule_ecole');
-- Sans condition sur deleted_at : un matricule n'est jamais rendu.
CREATE UNIQUE INDEX matricule_ecole_eleve_unique ON matricule_ecole (ecole_id, eleve_id);
CREATE UNIQUE INDEX matricule_ecole_matricule_unique ON matricule_ecole (ecole_id, lower(matricule));

-- Tuteur : connu d'une seule école (D23, D24) ----------------------------------------
CREATE TABLE tuteur (
    id             uuid PRIMARY KEY,
    ecole_id       uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    nom            text NOT NULL CONSTRAINT tuteur_nom_non_vide CHECK (btrim(nom) <> ''),
    prenom         text NOT NULL CONSTRAINT tuteur_prenom_non_vide CHECK (btrim(prenom) <> ''),
    telephone      text CONSTRAINT tuteur_telephone_format CHECK (telephone ~ '^\+224[0-9]{9}$'),
    profession     text,
    utilisateur_id uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT tuteur_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('tuteur');
CREATE UNIQUE INDEX tuteur_utilisateur_unique ON tuteur (ecole_id, utilisateur_id)
    WHERE utilisateur_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX tuteur_telephone ON tuteur (ecole_id, telephone);

-- Inscription : l'élève dans une école pour une année (D21, D22, D96, D97) ------------
CREATE TABLE inscription (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL,
    annee_scolaire_id      uuid NOT NULL,
    annee_id               uuid NOT NULL,
    eleve_id               uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    cycle_id               uuid NOT NULL,
    niveau_id              uuid NOT NULL,
    serie_id               uuid,
    -- Vide jusqu'à la répartition.
    classe_id              uuid,
    reparti_le             timestamptz,
    suffixe_homonyme       smallint CONSTRAINT inscription_suffixe_homonyme_positif CHECK (suffixe_homonyme > 0),
    date_entree            date NOT NULL,
    date_sortie            date,
    statut                 text NOT NULL DEFAULT 'inscrit' CONSTRAINT inscription_statut_valide
                               CHECK (statut IN ('inscrit', 'transfere', 'abandon', 'exclu')),
    redoublant             boolean NOT NULL DEFAULT false,
    inscription_origine_id uuid,
    CONSTRAINT inscription_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id, annee_id)
        REFERENCES annee_scolaire (id, ecole_id, annee_id) ON DELETE RESTRICT,
    CONSTRAINT inscription_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT inscription_niveau_fk FOREIGN KEY (niveau_id, cycle_id)
        REFERENCES niveau (id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT inscription_serie_fk FOREIGN KEY (niveau_id, serie_id)
        REFERENCES niveau_serie (niveau_id, serie_id) ON DELETE RESTRICT,
    CONSTRAINT inscription_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id, niveau_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id, niveau_id) ON DELETE RESTRICT,
    -- Un départ a toujours une date ; une inscription en cours n'en a jamais.
    CONSTRAINT inscription_sortie_coherente CHECK ((statut = 'inscrit') = (date_sortie IS NULL)),
    CONSTRAINT inscription_dates_ordre CHECK (date_sortie IS NULL OR date_sortie >= date_entree),
    -- Répartie = une classe et sa date ; un numéro d'homonyme seulement dans une classe.
    CONSTRAINT inscription_repartition_coherente CHECK (
        (classe_id IS NULL) = (reparti_le IS NULL)
        AND (suffixe_homonyme IS NULL OR classe_id IS NOT NULL)),
    CONSTRAINT inscription_origine_distincte CHECK (inscription_origine_id <> id),
    CONSTRAINT inscription_id_ecole_unique UNIQUE (id, ecole_id),
    CONSTRAINT inscription_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id),
    CONSTRAINT inscription_id_eleve_unique UNIQUE (id, eleve_id, annee_id),
    -- L'inscription précédente du même élève, la même année (changement de classe, D21).
    CONSTRAINT inscription_origine_fk FOREIGN KEY (inscription_origine_id, eleve_id, annee_id)
        REFERENCES inscription (id, eleve_id, annee_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('inscription');
SELECT outil_proteger_annee('inscription');
CREATE UNIQUE INDEX inscription_active_unique ON inscription (ecole_id, eleve_id, annee_id)
    WHERE statut = 'inscrit' AND deleted_at IS NULL;
CREATE UNIQUE INDEX inscription_origine_unique ON inscription (inscription_origine_id)
    WHERE inscription_origine_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX inscription_annee ON inscription (annee_scolaire_id, niveau_id);
CREATE INDEX inscription_classe ON inscription (classe_id) WHERE classe_id IS NOT NULL;
CREATE INDEX inscription_eleve ON inscription (eleve_id);

-- Dates dans l'année ; série exigée si le niveau en a (D16) ; série de la classe égale à
-- celle de l'inscription (une clé composite ne compare pas deux valeurs vides).
CREATE FUNCTION inscription_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    a annee_scolaire%ROWTYPE;
    serie_classe uuid;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO a FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF NEW.date_entree < a.date_debut OR NEW.date_entree > a.date_fin
       OR NEW.date_sortie < a.date_debut OR NEW.date_sortie > a.date_fin THEN
        RAISE EXCEPTION 'DATE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.serie_id IS NULL
       AND EXISTS (SELECT 1 FROM niveau_serie WHERE niveau_id = NEW.niveau_id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'SERIE_REQUISE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.classe_id IS NOT NULL THEN
        SELECT serie_id INTO serie_classe FROM classe WHERE id = NEW.classe_id FOR SHARE;
        IF serie_classe IS DISTINCT FROM NEW.serie_id THEN
            RAISE EXCEPTION 'CLASSE_AUTRE_SERIE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER inscription_controle BEFORE INSERT OR UPDATE ON inscription
    FOR EACH ROW EXECUTE FUNCTION inscription_controler();

-- Une année ne raccourcit pas au point de laisser une inscription dehors.
CREATE FUNCTION annee_scolaire_garder_inscriptions() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.date_debut, NEW.date_fin) IS DISTINCT FROM (OLD.date_debut, OLD.date_fin)
       AND EXISTS (SELECT 1 FROM inscription i
                    WHERE i.annee_scolaire_id = NEW.id AND i.deleted_at IS NULL
                      AND (i.date_entree < NEW.date_debut OR i.date_entree > NEW.date_fin
                           OR i.date_sortie < NEW.date_debut OR i.date_sortie > NEW.date_fin)) THEN
        RAISE EXCEPTION 'INSCRIPTION_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER annee_scolaire_inscriptions BEFORE UPDATE ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_garder_inscriptions();

-- Une classe qui a des élèves ne change pas de série.
CREATE FUNCTION classe_garder_serie() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.serie_id IS DISTINCT FROM OLD.serie_id
       AND EXISTS (SELECT 1 FROM inscription WHERE classe_id = NEW.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'CLASSE_NON_VIDE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER classe_eleves BEFORE UPDATE ON classe
    FOR EACH ROW EXECUTE FUNCTION classe_garder_serie();

-- Tutelle : qui répond de l'élève cette année (D23, D25, D75, D146) ---------------------
CREATE TABLE tutelle (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    tuteur_id         uuid NOT NULL,
    lien              text NOT NULL CONSTRAINT tutelle_lien_valide
                          CHECK (lien IN ('pere', 'mere', 'oncle', 'tante', 'frere', 'soeur', 'tuteur', 'autre')),
    contact_principal boolean NOT NULL DEFAULT false,
    acces_portail     boolean NOT NULL DEFAULT false,
    CONSTRAINT tutelle_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT tutelle_tuteur_fk FOREIGN KEY (tuteur_id, ecole_id)
        REFERENCES tuteur (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('tutelle');
SELECT outil_proteger_annee('tutelle');
CREATE UNIQUE INDEX tutelle_unique ON tutelle (inscription_id, tuteur_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX tutelle_contact_principal_unique ON tutelle (inscription_id)
    WHERE contact_principal AND deleted_at IS NULL;
CREATE INDEX tutelle_tuteur ON tutelle (tuteur_id);
