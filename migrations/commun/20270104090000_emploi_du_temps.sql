-- Emploi du temps, première partie (M9a ; section 14 de la référence, D98 à D104, D106 ;
-- D-049) : horaires, semaines types en versions datées, séances, conflits, indisponibilités
-- des enseignants, avis des enseignants. Jours : 1 = lundi … 7 = dimanche (D175).

-- Horaires d'une école, ou d'un cycle de l'école, pour une année (D98) ----------------------
CREATE TABLE grille_horaire (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    -- Vide : toute l'école.
    cycle_id          uuid REFERENCES cycle (id) ON DELETE RESTRICT,
    libelle           text NOT NULL CONSTRAINT grille_horaire_libelle_non_vide CHECK (btrim(libelle) <> ''),
    CONSTRAINT grille_horaire_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT grille_horaire_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('grille_horaire');
SELECT outil_proteger_annee('grille_horaire');
CREATE UNIQUE INDEX grille_horaire_unique ON grille_horaire
    (annee_scolaire_id, coalesce(cycle_id, '00000000-0000-0000-0000-000000000000'::uuid))
    WHERE deleted_at IS NULL;

-- Créneaux : durée libre, pas de chevauchement dans un jour (D99, D100) -----------------------
CREATE TABLE creneau (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    grille_id         uuid NOT NULL,
    jour              smallint NOT NULL CONSTRAINT creneau_jour_valide CHECK (jour BETWEEN 1 AND 7),
    heure_debut       time NOT NULL,
    heure_fin         time NOT NULL,
    type              text NOT NULL DEFAULT 'cours' CONSTRAINT creneau_type_valide CHECK (type IN ('cours', 'pause')),
    libelle           text CONSTRAINT creneau_libelle_non_vide CHECK (btrim(libelle) <> ''),
    CONSTRAINT creneau_heures_ordre CHECK (heure_debut < heure_fin),
    CONSTRAINT creneau_grille_fk FOREIGN KEY (grille_id, ecole_id, annee_scolaire_id)
        REFERENCES grille_horaire (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT creneau_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('creneau');
SELECT outil_proteger_annee('creneau');
ALTER TABLE creneau ADD CONSTRAINT creneau_chevauchement EXCLUDE USING gist (
    grille_id WITH =, jour WITH =,
    numrange(extract(epoch FROM heure_debut), extract(epoch FROM heure_fin)) WITH &&)
    WHERE (deleted_at IS NULL);

-- Pas de créneau un jour de repos de l'école ; un créneau d'une séance ne change plus (heures,
-- jour, type) ni ne se retire : on en pose un autre.
CREATE FUNCTION creneau_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND EXISTS (SELECT 1 FROM seance s WHERE s.deleted_at IS NULL
                                     AND OLD.id IN (s.creneau_debut_id, s.creneau_fin_id))
       AND (NEW.jour, NEW.heure_debut, NEW.heure_fin, NEW.type, NEW.deleted_at)
           IS DISTINCT FROM (OLD.jour, OLD.heure_debut, OLD.heure_fin, OLD.type, OLD.deleted_at) THEN
        RAISE EXCEPTION 'CRENEAU_UTILISE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NULL AND NEW.jour = ANY (
           SELECT unnest(jours_de_repos) FROM annee_scolaire WHERE id = NEW.annee_scolaire_id) THEN
        RAISE EXCEPTION 'JOUR_DE_REPOS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Versions datées de la semaine type (D101, D104) ------------------------------------------
CREATE TABLE version_emploi_du_temps (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    libelle               text NOT NULL
        CONSTRAINT version_emploi_du_temps_libelle_non_vide CHECK (btrim(libelle) <> ''),
    date_debut            date NOT NULL,
    -- Vide : jusqu'à la version suivante ou la fin de l'année.
    date_fin              date,
    statut                text NOT NULL DEFAULT 'brouillon' CONSTRAINT version_emploi_du_temps_statut_valide
        CHECK (statut IN ('brouillon', 'en_consultation', 'publiee', 'remplacee')),
    version_precedente_id uuid,
    motif_changement      text CONSTRAINT version_emploi_du_temps_motif_non_vide CHECK (btrim(motif_changement) <> ''),
    publiee_par           uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    publiee_le            timestamptz,
    CONSTRAINT version_emploi_du_temps_dates_ordre CHECK (date_fin IS NULL OR date_debut <= date_fin),
    CONSTRAINT version_emploi_du_temps_publication_coherente CHECK (
        (statut IN ('publiee', 'remplacee')) = (publiee_par IS NOT NULL)
        AND (publiee_par IS NULL) = (publiee_le IS NULL)),
    CONSTRAINT version_emploi_du_temps_remplacee_datee CHECK (statut <> 'remplacee' OR date_fin IS NOT NULL),
    CONSTRAINT version_emploi_du_temps_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT version_emploi_du_temps_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('version_emploi_du_temps');
SELECT outil_proteger_annee('version_emploi_du_temps');
ALTER TABLE version_emploi_du_temps ADD CONSTRAINT version_emploi_du_temps_precedente_fk
    FOREIGN KEY (version_precedente_id, ecole_id, annee_scolaire_id)
    REFERENCES version_emploi_du_temps (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT;
-- Une seule semaine type valable à une date.
ALTER TABLE version_emploi_du_temps ADD CONSTRAINT version_emploi_du_temps_chevauchement EXCLUDE USING gist (
    annee_scolaire_id WITH =, daterange(date_debut, date_fin, '[]') WITH &&)
    WHERE (deleted_at IS NULL AND statut IN ('publiee', 'remplacee'));
CREATE UNIQUE INDEX version_emploi_du_temps_libelle_unique ON version_emploi_du_temps
    (annee_scolaire_id, lower(btrim(libelle))) WHERE deleted_at IS NULL;

-- Séances d'une semaine type : une attribution, un jour, un ou plusieurs créneaux (D100) ------
CREATE TABLE seance (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    version_id        uuid NOT NULL,
    attribution_id    uuid NOT NULL,
    classe_id         uuid NOT NULL,
    -- Copie de l'enseignant de l'attribution au placement, figée à la publication.
    enseignant_id     uuid NOT NULL,
    jour              smallint NOT NULL CONSTRAINT seance_jour_valide CHECK (jour BETWEEN 1 AND 7),
    creneau_debut_id  uuid NOT NULL,
    creneau_fin_id    uuid NOT NULL,
    -- Les heures réelles, recopiées des créneaux : deux cycles peuvent avoir deux grilles.
    heure_debut       time NOT NULL,
    heure_fin         time NOT NULL,
    -- Vide : la salle habituelle de la classe (D102).
    salle_id          uuid,
    -- Placée à la main : une nouvelle génération ne la déplace pas.
    verrouillee       boolean NOT NULL DEFAULT false,
    CONSTRAINT seance_heures_ordre CHECK (heure_debut < heure_fin),
    CONSTRAINT seance_version_fk FOREIGN KEY (version_id, ecole_id, annee_scolaire_id)
        REFERENCES version_emploi_du_temps (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT seance_attribution_fk FOREIGN KEY (attribution_id, ecole_id, annee_scolaire_id, classe_id)
        REFERENCES attribution (id, ecole_id, annee_scolaire_id, classe_id) ON DELETE RESTRICT,
    CONSTRAINT seance_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT seance_creneau_debut_fk FOREIGN KEY (creneau_debut_id, ecole_id)
        REFERENCES creneau (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT seance_creneau_fin_fk FOREIGN KEY (creneau_fin_id, ecole_id)
        REFERENCES creneau (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT seance_salle_fk FOREIGN KEY (salle_id, ecole_id)
        REFERENCES salle (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT seance_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('seance');
SELECT outil_proteger_annee('seance');
CREATE INDEX seance_version_jour ON seance (version_id, jour) WHERE deleted_at IS NULL;

CREATE TRIGGER creneau_controle BEFORE INSERT OR UPDATE ON creneau
    FOR EACH ROW EXECUTE FUNCTION creneau_controler();

-- La grille d'une classe : celle de son cycle, sinon celle de l'école.
CREATE FUNCTION edt_grille_de(classe uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT g.id FROM classe c
      JOIN grille_horaire g ON g.annee_scolaire_id = c.annee_scolaire_id AND g.deleted_at IS NULL
                           AND (g.cycle_id = c.cycle_id OR g.cycle_id IS NULL)
     WHERE c.id = classe
     ORDER BY g.cycle_id NULLS LAST
     LIMIT 1
$$;

-- Une séance : version en préparation ; créneaux de la grille de sa classe, le même jour, dans
-- l'ordre, sans pause entre eux ; heures et enseignant recopiés.
CREATE FUNCTION seance_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    v text;
    d creneau%ROWTYPE;
    f creneau%ROWTYPE;
BEGIN
    SELECT statut INTO v FROM version_emploi_du_temps WHERE id = NEW.version_id FOR SHARE;
    IF v NOT IN ('brouillon', 'en_consultation') THEN
        RAISE EXCEPTION 'VERSION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.version_id <> OLD.version_id THEN
        RAISE EXCEPTION 'VERSION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO d FROM creneau WHERE id = NEW.creneau_debut_id AND deleted_at IS NULL;
    SELECT * INTO f FROM creneau WHERE id = NEW.creneau_fin_id AND deleted_at IS NULL;
    IF d.id IS NULL OR f.id IS NULL OR d.grille_id <> f.grille_id
       OR d.grille_id IS DISTINCT FROM edt_grille_de(NEW.classe_id) THEN
        RAISE EXCEPTION 'CRENEAU_HORS_GRILLE' USING ERRCODE = 'P0001';
    END IF;
    IF d.jour <> f.jour OR d.jour <> NEW.jour OR d.heure_debut > f.heure_debut THEN
        RAISE EXCEPTION 'CRENEAUX_INCOHERENTS' USING ERRCODE = 'P0001';
    END IF;
    IF EXISTS (SELECT 1 FROM creneau p WHERE p.grille_id = d.grille_id AND p.jour = d.jour
                 AND p.deleted_at IS NULL AND p.type = 'pause'
                 AND p.heure_debut >= d.heure_debut AND p.heure_fin <= f.heure_fin) THEN
        RAISE EXCEPTION 'SEANCE_SUR_PAUSE' USING ERRCODE = 'P0001';
    END IF;
    NEW.heure_debut := d.heure_debut;
    NEW.heure_fin := f.heure_fin;
    RETURN NEW;
END;
$$;
CREATE TRIGGER seance_controle BEFORE INSERT OR UPDATE ON seance
    FOR EACH ROW EXECUTE FUNCTION seance_controler();

-- Indisponibilités des enseignants (D103) ---------------------------------------------------
CREATE TABLE indisponibilite_enseignant (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    enseignant_id     uuid NOT NULL,
    jour              smallint NOT NULL CONSTRAINT indisponibilite_enseignant_jour_valide CHECK (jour BETWEEN 1 AND 7),
    heure_debut       time NOT NULL,
    heure_fin         time NOT NULL,
    -- Vides : toute l'année.
    date_debut        date,
    date_fin          date,
    -- L'enseignant n'a pas à dire où il travaille ailleurs.
    commentaire       text CONSTRAINT indisponibilite_enseignant_commentaire_non_vide CHECK (btrim(commentaire) <> ''),
    declaree_par      uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT indisponibilite_enseignant_heures_ordre CHECK (heure_debut < heure_fin),
    CONSTRAINT indisponibilite_enseignant_dates_ordre CHECK (date_debut IS NULL OR date_fin IS NULL OR date_debut <= date_fin),
    CONSTRAINT indisponibilite_enseignant_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT indisponibilite_enseignant_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('indisponibilite_enseignant');
SELECT outil_proteger_annee('indisponibilite_enseignant');

-- Avis des enseignants sur une version en consultation -------------------------------------
CREATE TABLE avis_enseignant (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    version_id        uuid NOT NULL,
    enseignant_id     uuid NOT NULL,
    texte             text NOT NULL CONSTRAINT avis_enseignant_texte_non_vide CHECK (btrim(texte) <> ''),
    statut            text NOT NULL DEFAULT 'envoye' CONSTRAINT avis_enseignant_statut_valide
        CHECK (statut IN ('envoye', 'pris_en_compte', 'non_retenu')),
    reponse           text CONSTRAINT avis_enseignant_reponse_non_vide CHECK (btrim(reponse) <> ''),
    traite_par        uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    traite_le         timestamptz,
    CONSTRAINT avis_enseignant_traitement_coherent CHECK (
        (statut <> 'envoye') = (traite_par IS NOT NULL) AND (traite_par IS NULL) = (traite_le IS NULL)),
    CONSTRAINT avis_enseignant_version_fk FOREIGN KEY (version_id, ecole_id, annee_scolaire_id)
        REFERENCES version_emploi_du_temps (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT avis_enseignant_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('avis_enseignant');
SELECT outil_proteger_annee('avis_enseignant');

-- Un avis s'envoie sur une version en consultation ; envoyé, son texte ne change plus.
CREATE FUNCTION avis_enseignant_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF (SELECT statut FROM version_emploi_du_temps WHERE id = NEW.version_id) <> 'en_consultation' THEN
            RAISE EXCEPTION 'VERSION_HORS_CONSULTATION' USING ERRCODE = 'P0001';
        END IF;
    ELSIF NEW.texte <> OLD.texte OR NEW.enseignant_id <> OLD.enseignant_id OR NEW.version_id <> OLD.version_id THEN
        RAISE EXCEPTION 'AVIS_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER avis_enseignant_controle BEFORE INSERT OR UPDATE ON avis_enseignant
    FOR EACH ROW EXECUTE FUNCTION avis_enseignant_controler();

-- Conflits bloquants d'une version (D106) : une classe, un enseignant ou une salle non
-- partageable dans deux séances qui se chevauchent ; une séance pendant une indisponibilité
-- de son enseignant (pendant la validité de la version).
CREATE FUNCTION edt_conflits_bloquants(v uuid) RETURNS bigint
LANGUAGE sql STABLE AS $$
    SELECT
      (SELECT count(*)
         FROM seance a
         JOIN seance b ON b.version_id = a.version_id AND a.id < b.id AND b.deleted_at IS NULL
                      AND a.jour = b.jour AND a.heure_debut < b.heure_fin AND b.heure_debut < a.heure_fin
         JOIN classe ca ON ca.id = a.classe_id
         JOIN classe cb ON cb.id = b.classe_id
         LEFT JOIN salle s ON s.id = coalesce(a.salle_id, ca.salle_id)
        WHERE a.version_id = v AND a.deleted_at IS NULL
          AND (a.classe_id = b.classe_id OR a.enseignant_id = b.enseignant_id
               OR (coalesce(a.salle_id, ca.salle_id) = coalesce(b.salle_id, cb.salle_id)
                   AND NOT s.partageable)))
    + (SELECT count(*)
         FROM seance a
         JOIN version_emploi_du_temps x ON x.id = a.version_id
         JOIN annee_scolaire y ON y.id = x.annee_scolaire_id
         JOIN indisponibilite_enseignant i ON i.enseignant_id = a.enseignant_id AND i.deleted_at IS NULL
                                          AND i.annee_scolaire_id = x.annee_scolaire_id
                                          AND i.jour = a.jour
                                          AND i.heure_debut < a.heure_fin AND a.heure_debut < i.heure_fin
                                          AND daterange(i.date_debut, i.date_fin, '[]')
                                              && daterange(x.date_debut, coalesce(x.date_fin, y.date_fin), '[]')
        WHERE a.version_id = v AND a.deleted_at IS NULL)
$$;

-- Une version : dans l'année ; brouillon ⇄ consultation → publiée (sans conflit bloquant) →
-- remplacée (datée) ; publiée, plus rien ne change, sauf son remplacement.
CREATE FUNCTION version_emploi_du_temps_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    y annee_scolaire%ROWTYPE;
    libres text[] := ARRAY['statut', 'date_fin', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT * INTO y FROM annee_scolaire WHERE id = NEW.annee_scolaire_id;
    IF NEW.date_debut < y.date_debut OR NEW.date_debut > y.date_fin
       OR (NEW.date_fin IS NOT NULL AND NEW.date_fin > y.date_fin) THEN
        RAISE EXCEPTION 'VERSION_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.statut <> 'brouillon' THEN
            RAISE EXCEPTION 'VERSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.statut IN ('publiee', 'remplacee') THEN
        IF NOT (OLD.statut = 'publiee' AND NEW.statut = 'remplacee')
           OR (to_jsonb(NEW) - libres) <> (to_jsonb(OLD) - libres) THEN
            RAISE EXCEPTION 'VERSION_FIGEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.statut <> OLD.statut THEN
        IF NOT ((OLD.statut, NEW.statut) IN (('brouillon', 'en_consultation'), ('en_consultation', 'brouillon'),
                                             ('brouillon', 'publiee'), ('en_consultation', 'publiee'))) THEN
            RAISE EXCEPTION 'VERSION_STATUT_INVALIDE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.statut = 'publiee' AND edt_conflits_bloquants(NEW.id) > 0 THEN
            RAISE EXCEPTION 'CONFLITS_BLOQUANTS' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER version_emploi_du_temps_controle BEFORE INSERT OR UPDATE ON version_emploi_du_temps
    FOR EACH ROW EXECUTE FUNCTION version_emploi_du_temps_controler();
