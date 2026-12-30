-- Réunir deux fiches qui ont déjà vécu (B51, D-112 ; D92, D94, D95 ; DATA_MODEL.md § 5).
--
-- La fusion de la tranche S3 a été écrite avant les notes, les absences, les frais et la discipline :
--   * une fiche avec un frais ne pouvait pas être réunie (clé composite avec l'élève) ;
--   * une ligne en double de l'année ne pouvait pas être mise de côté si elle avait des notes ;
--   * une sanction, un dossier reçu ou un relevé restait sur la ligne mise de côté.
-- Tout se passe dans une seule transaction, et seulement pendant une fusion (`pigment.fusion`).

-- L'inscription et ses frais changent d'élève dans la même transaction.
ALTER TABLE frais_du
    ALTER CONSTRAINT frais_du_inscription_fk DEFERRABLE INITIALLY IMMEDIATE;
ALTER TABLE derogation_impaye
    ALTER CONSTRAINT derogation_impaye_inscription_fk DEFERRABLE INITIALLY IMMEDIATE;
-- Un dossier reçu et ses notes rejoignent ensemble l'inscription gardée.
ALTER TABLE note_recue
    ALTER CONSTRAINT note_recue_transfert_fk DEFERRABLE INITIALLY IMMEDIATE;
ALTER TABLE absence_recue
    ALTER CONSTRAINT absence_recue_transfert_fk DEFERRABLE INITIALLY IMMEDIATE;

CREATE FUNCTION outil_fusion() RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT coalesce(current_setting('pigment.fusion', true), '') = 'on'
$$;

-- Vrai si la ligne est seulement marquée supprimée, pendant une fusion.
CREATE FUNCTION outil_mis_de_cote(avant jsonb, apres jsonb) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT outil_fusion() AND apres ->> 'deleted_at' IS NOT NULL
       AND avant - ARRAY['deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id']
         = apres - ARRAY['deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id']
$$;

-- Une autre école a cette fiche sous le même identifiant : l'élève est venu avec son dossier (la
-- fiche garde alors l'identifiant de là-bas), ou il est reparti d'ici avec un exeat (D-112, D92).
CREATE FUNCTION eleve_connu_ailleurs(eleve uuid, ecole uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (
        SELECT 1 FROM inscription i
         WHERE i.eleve_id = eleve AND i.ecole_id = ecole
           AND (EXISTS (SELECT 1 FROM transfert_recu r WHERE r.inscription_id = i.id
                          AND r.deleted_at IS NULL AND r.dossier #>> '{eleve,id}' = eleve::text)
                OR EXISTS (SELECT 1 FROM admission_recue r WHERE r.inscription_id = i.id
                             AND r.deleted_at IS NULL AND r.dossier #>> '{eleve,id}' = eleve::text)
                OR EXISTS (SELECT 1 FROM transfert t WHERE t.inscription_id = i.id
                             AND t.statut = 'emis' AND t.deleted_at IS NULL)))
$$;

-- Année clôturée : pendant une fusion, une ligne peut aussi suivre l'inscription gardée.
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'inscription_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
    decision text[] := ARRAY['decision', 'niveau_suivant_id', 'serie_suivante_id', 'date_decision',
                             'observation', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_TABLE_NAME IN ('paiement', 'paiement_ligne', 'derogation_impaye') THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        IF TG_OP = 'UPDATE' AND TG_TABLE_NAME = 'decision_fin_annee'
           AND (to_jsonb(NEW) - decision) = (to_jsonb(OLD) - decision)
           AND ((to_jsonb(OLD) ->> 'decision' = 'en_attente_examen'
                 AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'redouble'))
                OR (current_setting('pigment.releve', true) = 'on'
                    AND ((to_jsonb(OLD) ->> 'decision' = 'redouble'
                          AND to_jsonb(NEW) ->> 'decision' IN ('admis', 'en_attente_examen'))
                         OR (to_jsonb(OLD) ->> 'decision' = 'admis'
                             AND to_jsonb(NEW) ->> 'decision' = 'en_attente_examen')))) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Une note d'une période clôturée se met de côté avec la ligne en double ; un bulletin, une note de
-- conduite et un résultat d'examen blanc aussi.
CREATE OR REPLACE FUNCTION note_controler() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    e evaluation%ROWTYPE;
    i inscription%ROWTYPE;
BEGIN
    -- Mis de côté avec la ligne en double (D-112) : rien d'autre ne change.
    IF TG_OP = 'UPDATE' AND NEW.deleted_at IS NOT NULL
       AND outil_mis_de_cote(to_jsonb(OLD), to_jsonb(NEW)) THEN
        RETURN NEW;
    END IF;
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
    -- Vérifié à l'écriture du statut seulement : un justificatif refusé ensuite ne défait
    -- pas la note, sa requalification est proposée (D53).
    IF NEW.statut = 'absent_justifie'
       AND (TG_OP = 'INSERT' OR OLD.statut IS DISTINCT FROM NEW.statut OR OLD.deleted_at IS NOT NULL)
       AND NOT absent_justifie_permis(NEW.inscription_id, e.date) THEN
        RAISE EXCEPTION 'JUSTIFICATION_INCONNUE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.statut = 'dispense'
       AND NOT dispense_couvre(NEW.inscription_id,
                               (SELECT p.matiere_id FROM attribution a JOIN programme p ON p.id = a.programme_id
                                 WHERE a.id = e.attribution_id),
                               e.date) THEN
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

CREATE OR REPLACE FUNCTION bulletin_controler() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.statut <> 'valide' OR NOT outil_periode_fermee(NEW.calendrier_periode_id, NEW.classe_id) THEN
            RAISE EXCEPTION 'PERIODE_NON_CLOTUREE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    -- Mis de côté avec la ligne en double (D-112) : rien d'autre ne change.
    IF NEW.deleted_at IS NOT NULL AND outil_mis_de_cote(to_jsonb(OLD), to_jsonb(NEW)) THEN
        RETURN NEW;
    END IF;
    IF OLD.statut = 'annule' THEN
        RAISE EXCEPTION 'BULLETIN_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.inscription_id, NEW.classe_id, NEW.cycle_id, NEW.calendrier_id, NEW.calendrier_periode_id,
        NEW.base_notation, NEW.moyenne_generale, NEW.rang, NEW.effectif_classe, NEW.moyenne_classe,
        NEW.moyenne_max, NEW.moyenne_min, NEW.mention_id, NEW.date_generation, NEW.deleted_at,
        NEW.absences_justifiees, NEW.absences_non_justifiees, NEW.retards, NEW.departs_anticipes,
        NEW.note_conduite, NEW.jours_exclusion, NEW.sanctions)
       IS DISTINCT FROM
       (OLD.inscription_id, OLD.classe_id, OLD.cycle_id, OLD.calendrier_id, OLD.calendrier_periode_id,
        OLD.base_notation, OLD.moyenne_generale, OLD.rang, OLD.effectif_classe, OLD.moyenne_classe,
        OLD.moyenne_max, OLD.moyenne_min, OLD.mention_id, OLD.date_generation, OLD.deleted_at,
        OLD.absences_justifiees, OLD.absences_non_justifiees, OLD.retards, OLD.departs_anticipes,
        OLD.note_conduite, OLD.jours_exclusion, OLD.sanctions) THEN
        RAISE EXCEPTION 'BULLETIN_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION note_conduite_controler() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    i inscription%ROWTYPE;
    base numeric;
BEGIN
    -- Mis de côté avec la ligne en double (D-112) : rien d'autre ne change.
    IF TG_OP = 'UPDATE' AND NEW.deleted_at IS NOT NULL
       AND outil_mis_de_cote(to_jsonb(OLD), to_jsonb(NEW)) THEN
        RETURN NEW;
    END IF;
    IF NOT (SELECT note_conduite_active FROM annee_scolaire WHERE id = NEW.annee_scolaire_id) THEN
        RAISE EXCEPTION 'CONDUITE_INACTIVE' USING ERRCODE = 'P0001';
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id FOR SHARE;
    IF i.classe_id IS NULL THEN
        RAISE EXCEPTION 'ELEVE_NON_REPARTI' USING ERRCODE = 'P0001';
    END IF;
    SELECT k.base_notation INTO base
      FROM calendrier_periode cp JOIN calendrier k ON k.id = cp.calendrier_id
      JOIN classe c ON c.id = i.classe_id
     WHERE cp.id = NEW.calendrier_periode_id AND k.cycle_id = c.cycle_id
       AND k.annee_scolaire_id = NEW.annee_scolaire_id;
    IF base IS NULL THEN
        RAISE EXCEPTION 'PERIODE_AUTRE_CALENDRIER' USING ERRCODE = 'P0001';
    END IF;
    IF outil_periode_fermee(NEW.calendrier_periode_id, i.classe_id) THEN
        RAISE EXCEPTION 'PERIODE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    IF NEW.valeur > base THEN
        RAISE EXCEPTION 'NOTE_HORS_BAREME' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION resultat_examen_blanc_figer() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
BEGIN
    -- Mis de côté avec la ligne en double (D-112) : rien d'autre ne change.
    IF NEW.deleted_at IS NOT NULL AND outil_mis_de_cote(to_jsonb(OLD), to_jsonb(NEW)) THEN
        RETURN NEW;
    END IF;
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

CREATE OR REPLACE FUNCTION derogation_impaye_controler() RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    libres text[] := ARRAY['statut', 'retiree_par', 'retiree_le',
                           'version', 'updated_at', 'modifie_par', 'appareil_id'];
    suivent text[] := ARRAY['eleve_id', 'inscription_id',
                            'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    -- Réunir deux fiches (D-112) : la dérogation suit l'élève, rien d'autre ne change.
    IF outil_fusion() AND NEW.deleted_at IS NULL
       AND to_jsonb(NEW) - suivent = to_jsonb(OLD) - suivent THEN
        RETURN NEW;
    END IF;
    IF OLD.statut = 'retiree'
       OR NEW.deleted_at IS NOT NULL
       OR (to_jsonb(NEW) - libres) <> (to_jsonb(OLD) - libres) THEN
        RAISE EXCEPTION 'DEROGATION_FIGEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION releve_examen_national_controler() RETURNS trigger
LANGUAGE plpgsql
SET plan_cache_mode TO 'force_custom_plan' AS $$
DECLARE
    i inscription%ROWTYPE;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        -- Réunir deux fiches (D-112) : le relevé suit l'élève.
        IF NEW.examen_national_id <> OLD.examen_national_id
           OR (NOT outil_fusion() AND (NEW.inscription_id <> OLD.inscription_id
                                       OR NEW.eleve_id <> OLD.eleve_id)) THEN
            RAISE EXCEPTION 'RELEVE_IDENTITE_FIGEE' USING ERRCODE = 'P0001';
        END IF;
        RETURN NEW;
    END IF;
    SELECT * INTO i FROM inscription WHERE id = NEW.inscription_id;
    IF i.eleve_id <> NEW.eleve_id THEN
        RAISE EXCEPTION 'RELEVE_AUTRE_ELEVE' USING ERRCODE = 'P0001';
    END IF;
    IF i.niveau_id IS DISTINCT FROM (SELECT niveau_id FROM examen_national WHERE id = NEW.examen_national_id) THEN
        RAISE EXCEPTION 'RELEVE_AUTRE_NIVEAU' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Un dossier reçu peut rejoindre l'inscription gardée ; ce qu'il contient ne change pas (D-045 point 7).
CREATE OR REPLACE FUNCTION recu_fige() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    libres text[] := ARRAY['deleted_at', 'vu_le', 'updated_at', 'version',
                           'modifie_par', 'appareil_id'];
BEGIN
    IF outil_fusion() THEN
        libres := libres || ARRAY['inscription_id', 'rejoint'];
    END IF;
    IF OLD.deleted_at IS NOT NULL OR to_jsonb(NEW) - libres <> to_jsonb(OLD) - libres THEN
        RAISE EXCEPTION 'RECU_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;

-- Inscription ou réinscription, jamais les deux (D-098) : un élève revenu, inscrit et payé comme un
-- nouveau, puis réuni à son ancienne fiche, ne doit pas la réinscription en plus.
CREATE OR REPLACE FUNCTION frais_demande_a(type_id uuid, genre text, ecole uuid, eleve uuid, annee uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN genre NOT IN ('inscription', 'reinscription') THEN true
        ELSE (
            WITH ancien AS (
                SELECT EXISTS (
                    SELECT 1 FROM inscription i
                      JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
                      JOIN annee_scolaire ici ON ici.id = annee
                     WHERE i.ecole_id = ecole AND i.eleve_id = eleve AND i.deleted_at IS NULL
                       AND a.date_debut < ici.date_debut) AS oui)
            SELECT CASE
                WHEN genre = 'reinscription' THEN ancien.oui AND NOT EXISTS (
                    SELECT 1 FROM frais_du f JOIN type_frais t ON t.id = f.type_frais_id
                     WHERE f.ecole_id = ecole AND f.eleve_id = eleve AND f.annee_scolaire_id = annee
                       AND f.statut = 'actif' AND f.deleted_at IS NULL AND t.categorie = 'inscription')
                -- Sans frais de réinscription chiffré, l'inscription se demande à tous, chaque année.
                ELSE NOT ancien.oui OR NOT EXISTS (
                    SELECT 1 FROM type_frais t JOIN tarif r ON r.type_frais_id = t.id
                     WHERE t.ecole_id = ecole AND t.categorie = 'reinscription' AND t.actif
                       AND t.obligatoire AND t.deleted_at IS NULL AND t.id <> type_id
                       AND r.annee_scolaire_id = annee AND r.deleted_at IS NULL)
            END FROM ancien)
    END
$$;
