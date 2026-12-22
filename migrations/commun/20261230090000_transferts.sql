-- Transferts entre écoles, première partie (T7 TR1, D-044 ; D17, D21, D25, D26, D33).
-- Chaque serveur ne tient que ses données : l'école d'origine garde l'exeat (`transfert`),
-- l'école d'accueil garde ce qu'elle a reçu (`transfert_recu`, `note_recue`,
-- `absence_recue`), telles quelles, sans copier les évaluations ni les classes de l'autre.

-- --- Exeat : émis par l'école d'origine (D26) ------------------------------------------
CREATE TABLE transfert (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    -- Imprimé sur l'exeat ; unique sur toute la plateforme (le préfixe vient de l'école).
    code              text NOT NULL CONSTRAINT transfert_code_non_vide CHECK (btrim(code) <> ''),
    date_emission     date NOT NULL,
    motif             text CONSTRAINT transfert_motif_court CHECK (length(motif) <= 500),
    -- L'école d'accueil, si on la connaît : un nom, car l'origine ne connaît pas les autres
    -- écoles **[ADAPTATION]**.
    destination       text CONSTRAINT transfert_destination_courte CHECK (length(destination) <= 200),
    statut            text NOT NULL DEFAULT 'emis'
                          CONSTRAINT transfert_statut_valide CHECK (statut IN ('emis', 'annule')),
    motif_annulation  text,
    annule_par        uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    annule_le         timestamptz,
    CONSTRAINT transfert_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT transfert_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT transfert_annulation_coherente CHECK (
        (statut = 'annule') = (annule_le IS NOT NULL AND annule_par IS NOT NULL
                               AND motif_annulation IS NOT NULL AND btrim(motif_annulation) <> '')),
    CONSTRAINT transfert_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('transfert');
SELECT outil_proteger_annee('transfert');
-- Jamais rendu : un code imprimé ne sert qu'une fois, même annulé.
CREATE UNIQUE INDEX transfert_code_unique ON transfert (upper(code));
CREATE UNIQUE INDEX transfert_inscription_unique ON transfert (inscription_id)
    WHERE statut = 'emis' AND deleted_at IS NULL;

-- L'exeat suit l'inscription : émis, elle est transférée à sa date ; jamais d'exeat sur une
-- inscription en cours, ni d'inscription en cours avec un exeat émis.
CREATE FUNCTION transfert_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    i record;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF (NEW.inscription_id, NEW.code, NEW.date_emission, NEW.ecole_id, NEW.annee_scolaire_id)
           IS DISTINCT FROM
           (OLD.inscription_id, OLD.code, OLD.date_emission, OLD.ecole_id, OLD.annee_scolaire_id) THEN
            RAISE EXCEPTION 'TRANSFERT_FIGE' USING ERRCODE = 'P0001';
        END IF;
        IF OLD.statut = 'annule' THEN
            RAISE EXCEPTION 'TRANSFERT_ANNULE' USING ERRCODE = 'P0001';
        END IF;
        IF NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL THEN
            RAISE EXCEPTION 'TRANSFERT_FIGE' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    IF NEW.statut = 'emis' THEN
        SELECT statut, date_sortie INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
        IF i.statut <> 'transfere' OR i.date_sortie IS DISTINCT FROM NEW.date_emission THEN
            RAISE EXCEPTION 'EXEAT_SANS_DEPART' USING ERRCODE = 'P0001';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER transfert_controle BEFORE INSERT OR UPDATE ON transfert
    FOR EACH ROW EXECUTE FUNCTION transfert_controler();

-- Et l'inscription ne revient pas (ni ne change de date de sortie) tant que son exeat est
-- émis : il faut l'annuler d'abord.
CREATE FUNCTION inscription_garder_exeat() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.statut IS DISTINCT FROM OLD.statut OR NEW.date_sortie IS DISTINCT FROM OLD.date_sortie)
       AND EXISTS (SELECT 1 FROM transfert t WHERE t.inscription_id = NEW.id
                     AND t.statut = 'emis' AND t.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'EXEAT_EMIS' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER inscription_exeat BEFORE UPDATE ON inscription
    FOR EACH ROW EXECUTE FUNCTION inscription_garder_exeat();

-- --- Ce que l'école d'accueil a reçu ---------------------------------------------------
-- Pas de clé vers l'exeat ni vers l'école d'origine : ni l'un ni l'autre n'existe sur le
-- serveur d'accueil (au cloud, les deux s'y trouvent).
CREATE TABLE transfert_recu (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    transfert_id      uuid NOT NULL,
    code              text NOT NULL CONSTRAINT transfert_recu_code_non_vide CHECK (btrim(code) <> ''),
    ecole_origine_id  uuid NOT NULL,
    ecole_origine_nom text NOT NULL CONSTRAINT transfert_recu_ecole_origine_nom_non_vide
                          CHECK (btrim(ecole_origine_nom) <> ''),
    date_emission     date NOT NULL,
    inscription_origine_id uuid NOT NULL,
    -- Le dossier tel que reçu (bulletins de l'origine compris), pour le parcours et le
    -- contrôle par le cloud (TR2).
    dossier           jsonb NOT NULL,
    recu_par          uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT transfert_recu_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT transfert_recu_autre_ecole CHECK (ecole_origine_id <> ecole_id),
    CONSTRAINT transfert_recu_id_ecole_unique UNIQUE (id, ecole_id),
    CONSTRAINT transfert_recu_id_inscription_unique UNIQUE (id, inscription_id)
);
SELECT outil_preparer_table('transfert_recu');
SELECT outil_proteger_annee('transfert_recu');
-- Un exeat se reçoit une fois, dans une seule école (au cloud, toutes écoles confondues).
CREATE UNIQUE INDEX transfert_recu_unique ON transfert_recu (transfert_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX transfert_recu_inscription_unique ON transfert_recu (inscription_id)
    WHERE deleted_at IS NULL;

-- Une note de l'école d'origine, gardée telle quelle : la matière, le type et la période
-- nationale suffisent à la ranger dans les moyennes de l'accueil (D33).
CREATE TABLE note_recue (
    id                 uuid PRIMARY KEY,
    ecole_id           uuid NOT NULL,
    annee_scolaire_id  uuid NOT NULL,
    transfert_recu_id  uuid NOT NULL,
    inscription_id     uuid NOT NULL,
    periode_id         uuid NOT NULL REFERENCES periode (id) ON DELETE RESTRICT,
    matiere_id         uuid NOT NULL REFERENCES matiere (id) ON DELETE RESTRICT,
    type_evaluation_id uuid NOT NULL REFERENCES type_evaluation (id) ON DELETE RESTRICT,
    date               date NOT NULL,
    libelle            text,
    note_sur           numeric(5,2) NOT NULL CONSTRAINT note_recue_note_sur_positive CHECK (note_sur > 0),
    statut             text NOT NULL CONSTRAINT note_recue_statut_valide CHECK (statut IN
                           ('non_saisie', 'notee', 'absent', 'absent_justifie', 'dispense')),
    valeur             numeric(5,2) CONSTRAINT note_recue_valeur_positive CHECK (valeur >= 0),
    compte_dans_moyenne boolean NOT NULL DEFAULT true,
    CONSTRAINT note_recue_valeur_coherente CHECK ((statut = 'notee') = (valeur IS NOT NULL)),
    CONSTRAINT note_recue_valeur_bareme CHECK (valeur IS NULL OR valeur <= note_sur),
    CONSTRAINT note_recue_transfert_fk FOREIGN KEY (transfert_recu_id, inscription_id)
        REFERENCES transfert_recu (id, inscription_id) ON DELETE RESTRICT,
    CONSTRAINT note_recue_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('note_recue');
SELECT outil_proteger_annee('note_recue');
CREATE INDEX note_recue_inscription ON note_recue (inscription_id, periode_id);

-- Une absence de l'école d'origine, si elle a choisi de les transmettre.
CREATE TABLE absence_recue (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    transfert_recu_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    date              date NOT NULL,
    demi_journee      text NOT NULL CONSTRAINT absence_recue_demi_journee_valide
                          CHECK (demi_journee IN ('matin', 'apres_midi', 'journee')),
    type              text NOT NULL CONSTRAINT absence_recue_type_valide
                          CHECK (type IN ('absence', 'retard', 'depart_anticipe')),
    justifiee         boolean NOT NULL,
    CONSTRAINT absence_recue_transfert_fk FOREIGN KEY (transfert_recu_id, inscription_id)
        REFERENCES transfert_recu (id, inscription_id) ON DELETE RESTRICT,
    CONSTRAINT absence_recue_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('absence_recue');
SELECT outil_proteger_annee('absence_recue');
CREATE INDEX absence_recue_inscription ON absence_recue (inscription_id, date);

-- Ce qui a été reçu ne se retouche pas : la trace de l'origine reste la même.
CREATE FUNCTION recu_fige() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'RECU_FIGE' USING ERRCODE = 'P0001';
END;
$$;
CREATE TRIGGER transfert_recu_fige BEFORE UPDATE ON transfert_recu
    FOR EACH ROW EXECUTE FUNCTION recu_fige();
CREATE TRIGGER note_recue_fige BEFORE UPDATE ON note_recue
    FOR EACH ROW EXECUTE FUNCTION recu_fige();
CREATE TRIGGER absence_recue_fige BEFORE UPDATE ON absence_recue
    FOR EACH ROW EXECUTE FUNCTION recu_fige();

-- --- Compteurs d'absences du bulletin : les absences reçues comptent aussi --------------
-- Reprend la dernière définition (`assiduite_justification`) et y ajoute les absences
-- reçues de l'école d'origine (déjà filtrées par ses jours sans cours).
CREATE OR REPLACE FUNCTION compteurs_absences(inscription uuid, du date, au date)
RETURNS TABLE (absences_justifiees integer, absences_non_justifiees integer,
               retards integer, departs_anticipes integer)
LANGUAGE sql STABLE AS $$
    WITH lignes AS (
        SELECT a.date, a.demi_journee, a.type, a.statut = 'justifiee' AS justifiee
          FROM absence a
         WHERE a.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
           AND a.date BETWEEN du AND au AND a.deleted_at IS NULL
           AND pas_de_cours(a.classe_id, a.date, a.demi_journee) IS NULL
        UNION ALL
        SELECT r.date, r.demi_journee, r.type, r.justifiee
          FROM absence_recue r
         WHERE r.inscription_id IN (SELECT inscriptions_de_la_chaine(inscription))
           AND r.date BETWEEN du AND au AND r.deleted_at IS NULL),
    demis AS (
        SELECT CASE WHEN demi_journee = 'journee' THEN 2 ELSE 1 END AS poids,
               bool_and(justifiee) AS justifiee
          FROM lignes WHERE type = 'absence'
         GROUP BY date, demi_journee)
    SELECT coalesce((SELECT sum(poids) FROM demis WHERE justifiee), 0)::integer,
           coalesce((SELECT sum(poids) FROM demis WHERE NOT justifiee), 0)::integer,
           (SELECT count(*) FROM lignes WHERE type = 'retard')::integer,
           (SELECT count(*) FROM lignes WHERE type = 'depart_anticipe')::integer
$$;
