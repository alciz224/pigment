-- Tranche T4 — Assiduité, sous-étape A1 : réglages de l'année, motifs d'absence, jours sans
-- cours, appels, absences (DATA_MODEL.md § 10, D-028 ; référence sections 12 et 14).
-- D49, D50, D51, D52, D56, D58, D59, D97, D171, D172, D174, D175, D176.
--
-- Tenu par la base :
--   * le mode d'appel se fige dès la première absence de l'année ;
--   * une absence ou un appel : dans l'année, dans le mode de l'année (journée entière en
--     mode début et fin, cours en mode par cours), jamais sur un jour sans cours ni un jour
--     de repos — vérifié quand la ligne naît ou change de clé, pas quand on la justifie : un
--     jour déclaré sans cours après coup ne supprime rien (D172) ;
--   * une absence : élève de la classe et inscrit à la date ; une seule par élève, date,
--     demi-journée et cours ; justification complète (motif, justificatif, décision) ;
--   * un appel par classe, date, demi-journée, cours et moment ;
--   * une inscription qui a des absences ne se supprime pas ; avec une absence de cours, elle
--     ne change plus de classe (D97) ; une attribution appelée ne se retire pas.

-- Réglages de l'année (D49, D51, D52, D56, D58) ------------------------------------------
ALTER TABLE annee_scolaire
    ADD COLUMN mode_appel text NOT NULL DEFAULT 'demi_journee'
        CONSTRAINT annee_scolaire_mode_appel_valide
        CHECK (mode_appel IN ('demi_journee', 'cours', 'debut_fin_journee')),
    ADD COLUMN delai_justification_jours smallint NOT NULL DEFAULT 7
        CONSTRAINT annee_scolaire_delai_justification_positif CHECK (delai_justification_jours >= 0),
    ADD COLUMN seuil_alerte_absences smallint
        CONSTRAINT annee_scolaire_seuil_alerte_positif CHECK (seuil_alerte_absences > 0),
    ADD COLUMN afficher_absences_bulletin boolean NOT NULL DEFAULT true,
    ADD COLUMN transmettre_absences_transfert boolean NOT NULL DEFAULT true;

-- Motifs d'absence (nationale, D50) ------------------------------------------------------
CREATE TABLE motif_absence (
    id      uuid PRIMARY KEY,
    libelle text NOT NULL CONSTRAINT motif_absence_libelle_non_vide CHECK (btrim(libelle) <> '')
);
SELECT outil_preparer_table('motif_absence');
SELECT outil_preparer_referentiel('motif_absence');

-- Cible des clés composites -----------------------------------------------------------------
ALTER TABLE classe ADD CONSTRAINT classe_id_annee_unique UNIQUE (id, ecole_id, annee_scolaire_id);

-- Jours sans cours (D171, D172, D175) --------------------------------------------------------
CREATE TABLE jour_sans_cours (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    date_debut        date NOT NULL,
    date_fin          date NOT NULL,
    -- Vide : journées entières.
    demi_journee      text CONSTRAINT jour_sans_cours_demi_journee_valide
                          CHECK (demi_journee IN ('matin', 'apres_midi')),
    -- Vide : toute l'école.
    cycle_id          uuid,
    motif             text NOT NULL CONSTRAINT jour_sans_cours_motif_valide CHECK (motif IN
                          ('ferie', 'vacances', 'examen', 'evenement', 'empechement_politique',
                           'empechement_naturel', 'autre')),
    libelle           text NOT NULL CONSTRAINT jour_sans_cours_libelle_non_vide CHECK (btrim(libelle) <> ''),
    CONSTRAINT jour_sans_cours_dates_ordre CHECK (date_fin >= date_debut),
    CONSTRAINT jour_sans_cours_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT jour_sans_cours_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('jour_sans_cours');
SELECT outil_proteger_annee('jour_sans_cours');
CREATE INDEX jour_sans_cours_annee ON jour_sans_cours (annee_scolaire_id, date_debut)
    WHERE deleted_at IS NULL;

CREATE FUNCTION jour_sans_cours_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    a annee_scolaire%ROWTYPE;
BEGIN
    IF NEW.deleted_at IS NOT NULL THEN
        RETURN NEW;
    END IF;
    SELECT * INTO a FROM annee_scolaire WHERE id = NEW.annee_scolaire_id;
    IF NEW.date_debut < a.date_debut OR NEW.date_fin > a.date_fin THEN
        RAISE EXCEPTION 'JOUR_SANS_COURS_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER jour_sans_cours_controle BEFORE INSERT OR UPDATE ON jour_sans_cours
    FOR EACH ROW EXECUTE FUNCTION jour_sans_cours_controler();

-- Un jour sans cours couvre-t-il ce jour et cette demi-journée d'une classe de ce cycle ? Une
-- journée entière (mode début et fin) n'est couverte que par une journée entière.
CREATE FUNCTION jour_sans_cours_couvre(j jour_sans_cours, cycle uuid, jour date, demi text)
RETURNS boolean
LANGUAGE sql IMMUTABLE AS $$
    SELECT j.deleted_at IS NULL
       AND jour BETWEEN j.date_debut AND j.date_fin
       AND (j.cycle_id IS NULL OR j.cycle_id = cycle)
       AND (j.demi_journee IS NULL OR (demi <> 'journee' AND j.demi_journee = demi))
$$;

-- Ce qui ferme une classe à une date et une demi-journée : un jour de repos de l'année, ou un
-- jour sans cours qui la couvre. Rend le libellé, ou rien.
CREATE FUNCTION pas_de_cours(classe uuid, jour date, demi text) RETURNS text
LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT 'Jour de repos'
           FROM classe c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
          WHERE c.id = classe AND extract(isodow FROM jour)::smallint = ANY (a.jours_de_repos)),
        (SELECT j.libelle
           FROM classe c JOIN jour_sans_cours j ON j.annee_scolaire_id = c.annee_scolaire_id
          WHERE c.id = classe AND jour_sans_cours_couvre(j, c.cycle_id, jour, demi)
          ORDER BY j.date_debut, j.id
          LIMIT 1))
$$;

-- Ce que l'appel ou l'absence doit respecter dans l'année : ses dates et son mode.
CREATE FUNCTION assiduite_controler_annee(annee uuid, jour date, demi text, attribution uuid)
RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    a annee_scolaire%ROWTYPE;
BEGIN
    -- En partage : un changement de mode attend cette écriture, ou elle l'attend.
    SELECT * INTO a FROM annee_scolaire WHERE id = annee FOR SHARE;
    IF jour < a.date_debut OR jour > a.date_fin THEN
        RAISE EXCEPTION 'ABSENCE_HORS_ANNEE' USING ERRCODE = 'P0001';
    END IF;
    IF (demi = 'journee') <> (a.mode_appel = 'debut_fin_journee')
       OR (attribution IS NOT NULL) <> (a.mode_appel = 'cours') THEN
        RAISE EXCEPTION 'MODE_APPEL_AUTRE' USING ERRCODE = 'P0001';
    END IF;
END;
$$;

-- Appel : une trace par appel fait, même sans absent (D176, D174) ---------------------------
CREATE TABLE appel (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL,
    annee_scolaire_id      uuid NOT NULL,
    classe_id              uuid NOT NULL,
    date                   date NOT NULL,
    demi_journee           text NOT NULL CONSTRAINT appel_demi_journee_valide
                               CHECK (demi_journee IN ('matin', 'apres_midi', 'journee')),
    attribution_id         uuid,
    moment                 text CONSTRAINT appel_moment_valide CHECK (moment IN ('debut', 'fin')),
    -- L'auteur de la saisie, pas le compte qui l'a synchronisée.
    fait_par               uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    -- L'heure de l'appareil qui l'a fait ; celle du serveur à l'arrivée.
    fait_le                timestamptz NOT NULL,
    recu_le                timestamptz NOT NULL,
    ecart_horloge_secondes integer,
    signales               integer NOT NULL DEFAULT 0 CONSTRAINT appel_signales_positif CHECK (signales >= 0),
    CONSTRAINT appel_moment_coherent CHECK ((demi_journee = 'journee') = (moment IS NOT NULL)),
    CONSTRAINT appel_attribution_coherente CHECK (attribution_id IS NULL OR demi_journee <> 'journee'),
    CONSTRAINT appel_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT appel_attribution_fk FOREIGN KEY (attribution_id, ecole_id, annee_scolaire_id, classe_id)
        REFERENCES attribution (id, ecole_id, annee_scolaire_id, classe_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('appel');
SELECT outil_proteger_annee('appel');
ALTER TABLE appel ADD CONSTRAINT appel_unique EXCLUDE USING btree (
    classe_id WITH =, date WITH =, demi_journee WITH =,
    (coalesce(attribution_id, '00000000-0000-0000-0000-000000000000'::uuid)) WITH =,
    (coalesce(moment, '')) WITH =) WHERE (deleted_at IS NULL);
CREATE INDEX appel_date ON appel (annee_scolaire_id, date) WHERE deleted_at IS NULL;

CREATE FUNCTION appel_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL
       OR (TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL
           AND (NEW.classe_id, NEW.date, NEW.demi_journee, NEW.attribution_id)
               IS NOT DISTINCT FROM (OLD.classe_id, OLD.date, OLD.demi_journee, OLD.attribution_id)) THEN
        RETURN NEW;
    END IF;
    PERFORM assiduite_controler_annee(NEW.annee_scolaire_id, NEW.date, NEW.demi_journee, NEW.attribution_id);
    IF pas_de_cours(NEW.classe_id, NEW.date, NEW.demi_journee) IS NOT NULL THEN
        RAISE EXCEPTION 'PAS_DE_COURS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER appel_controle BEFORE INSERT OR UPDATE ON appel
    FOR EACH ROW EXECUTE FUNCTION appel_controler();

-- Absence : ce qui manque, et rien d'autre (D49, D50, D58, D59) -----------------------------
-- [ADAPTATION] la classe est recopiée de l'inscription au moment de l'appel : clé composite
-- vers l'attribution, et lecture de l'appel d'une classe sans passer par les inscriptions.
CREATE TABLE absence (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    classe_id         uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    date              date NOT NULL,
    demi_journee      text NOT NULL CONSTRAINT absence_demi_journee_valide
                          CHECK (demi_journee IN ('matin', 'apres_midi', 'journee')),
    attribution_id    uuid,
    type              text NOT NULL DEFAULT 'absence' CONSTRAINT absence_type_valide
                          CHECK (type IN ('absence', 'retard', 'depart_anticipe')),
    minutes_retard    smallint CONSTRAINT absence_minutes_retard_positif CHECK (minutes_retard > 0),
    heure_depart      time,
    statut            text NOT NULL DEFAULT 'non_justifiee' CONSTRAINT absence_statut_valide
                          CHECK (statut IN ('non_justifiee', 'en_attente', 'justifiee', 'refusee')),
    -- Faux après l'appel du début, tant que celui de fin n'a pas tranché (D59).
    journee_confirmee boolean NOT NULL DEFAULT true,
    motif_absence_id  uuid REFERENCES motif_absence (id) ON DELETE RESTRICT,
    justificatif      text CONSTRAINT absence_justificatif_valide
                          CHECK (justificatif IN ('certificat_medical', 'mot_tuteur', 'convocation', 'autre')),
    commentaire       text CONSTRAINT absence_commentaire_non_vide CHECK (btrim(commentaire) <> ''),
    signalee_par      uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    decidee_par       uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    decidee_le        timestamptz,
    CONSTRAINT absence_minutes_coherentes CHECK (minutes_retard IS NULL OR type = 'retard'),
    -- En début et fin de journée, on sait seulement que l'élève est arrivé après l'appel.
    CONSTRAINT absence_retard_mesure CHECK (
        type <> 'retard' OR minutes_retard IS NOT NULL OR demi_journee = 'journee'),
    CONSTRAINT absence_heure_depart_coherente CHECK (heure_depart IS NULL OR type = 'depart_anticipe'),
    CONSTRAINT absence_attribution_coherente CHECK (attribution_id IS NULL OR demi_journee <> 'journee'),
    CONSTRAINT absence_confirmation_coherente CHECK (journee_confirmee OR demi_journee = 'journee'),
    CONSTRAINT absence_motif_requis CHECK (
        statut NOT IN ('en_attente', 'justifiee') OR motif_absence_id IS NOT NULL),
    CONSTRAINT absence_justificatif_requis CHECK (statut <> 'justifiee' OR justificatif IS NOT NULL),
    CONSTRAINT absence_decision_coherente CHECK (
        (statut IN ('justifiee', 'refusee')) = (decidee_par IS NOT NULL)
        AND (decidee_par IS NULL) = (decidee_le IS NULL)),
    CONSTRAINT absence_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT absence_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT absence_attribution_fk FOREIGN KEY (attribution_id, ecole_id, annee_scolaire_id, classe_id)
        REFERENCES attribution (id, ecole_id, annee_scolaire_id, classe_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('absence');
SELECT outil_proteger_annee('absence');
ALTER TABLE absence ADD CONSTRAINT absence_unique EXCLUDE USING btree (
    inscription_id WITH =, date WITH =, demi_journee WITH =,
    (coalesce(attribution_id, '00000000-0000-0000-0000-000000000000'::uuid)) WITH =)
    WHERE (deleted_at IS NULL);
CREATE INDEX absence_classe_date ON absence (classe_id, date) WHERE deleted_at IS NULL;
CREATE INDEX absence_annee ON absence (annee_scolaire_id) WHERE deleted_at IS NULL;

CREATE FUNCTION absence_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i inscription%ROWTYPE;
BEGIN
    IF NEW.deleted_at IS NOT NULL
       OR (TG_OP = 'UPDATE' AND OLD.deleted_at IS NULL
           AND (NEW.inscription_id, NEW.classe_id, NEW.date, NEW.demi_journee, NEW.attribution_id)
               IS NOT DISTINCT FROM
               (OLD.inscription_id, OLD.classe_id, OLD.date, OLD.demi_journee, OLD.attribution_id)) THEN
        RETURN NEW;
    END IF;
    PERFORM assiduite_controler_annee(NEW.annee_scolaire_id, NEW.date, NEW.demi_journee, NEW.attribution_id);
    -- En partage : un changement de classe attend l'appel, ou l'appel l'attend.
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.deleted_at IS NOT NULL OR i.classe_id IS DISTINCT FROM NEW.classe_id THEN
        RAISE EXCEPTION 'ABSENCE_AUTRE_CLASSE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.date < i.date_entree OR NEW.date > i.date_sortie THEN
        RAISE EXCEPTION 'ABSENCE_HORS_INSCRIPTION' USING ERRCODE = 'P0001';
    END IF;
    IF pas_de_cours(NEW.classe_id, NEW.date, NEW.demi_journee) IS NOT NULL THEN
        RAISE EXCEPTION 'PAS_DE_COURS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER absence_controle BEFORE INSERT OR UPDATE ON absence
    FOR EACH ROW EXECUTE FUNCTION absence_controler();

-- D58 : le mode d'appel se fige dès la première absence de l'année.
CREATE FUNCTION annee_scolaire_figer_mode() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.mode_appel <> OLD.mode_appel
       AND EXISTS (SELECT 1 FROM absence WHERE annee_scolaire_id = OLD.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'MODE_APPEL_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER annee_scolaire_mode BEFORE UPDATE ON annee_scolaire
    FOR EACH ROW EXECUTE FUNCTION annee_scolaire_figer_mode();

-- D22, D97 : une inscription qui a des absences ne se supprime pas ; une absence de cours
-- désigne un cours de la classe, l'inscription ne change donc plus de classe.
CREATE FUNCTION inscription_garder_absences() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
       AND EXISTS (SELECT 1 FROM absence WHERE inscription_id = OLD.id AND deleted_at IS NULL) THEN
        RAISE EXCEPTION 'INSCRIPTION_AVEC_ABSENCES' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.classe_id IS DISTINCT FROM OLD.classe_id
       AND EXISTS (SELECT 1 FROM absence WHERE inscription_id = OLD.id AND deleted_at IS NULL
                     AND attribution_id IS NOT NULL) THEN
        RAISE EXCEPTION 'INSCRIPTION_ABSENCE_COURS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER inscription_absences BEFORE UPDATE ON inscription
    FOR EACH ROW EXECUTE FUNCTION inscription_garder_absences();

-- Une attribution appelée ne se retire pas (l'enseignant peut être remplacé).
CREATE FUNCTION attribution_garder_appels() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
       AND (EXISTS (SELECT 1 FROM appel WHERE attribution_id = OLD.id AND deleted_at IS NULL)
            OR EXISTS (SELECT 1 FROM absence WHERE attribution_id = OLD.id AND deleted_at IS NULL)) THEN
        RAISE EXCEPTION 'ATTRIBUTION_APPELEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER attribution_appels BEFORE UPDATE ON attribution
    FOR EACH ROW EXECUTE FUNCTION attribution_garder_appels();
