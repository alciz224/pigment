-- Tranche T1 — Scolarité, doublons et fusion, portée école (DATA_MODEL.md § 5 ; référence
-- section 8, `core/doublons.py`). D91, D92, D93, D94, D95, D95bis.
--
-- Portée globale (référence `portees.py`) : doublons et fusions suivent la fiche élève.
-- Tenu par la base :
--   * une paire écrite dans un seul ordre, une seule fois par école ;
--   * une paire tranchée dit qui l'a tranchée et quand ;
--   * une fiche n'est fusionnée (activement) qu'une fois ;
--   * aucune inscription sur une fiche fusionnée ;
--   * pendant une fusion seulement, une année clôturée accepte le changement d'élève d'une
--     inscription et la suppression logique d'une inscription en double, rien d'autre.

CREATE TABLE doublon_potentiel (
    id          uuid PRIMARY KEY,
    eleve_a_id  uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    eleve_b_id  uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    niveau      text NOT NULL CONSTRAINT doublon_potentiel_niveau_valide
                    CHECK (niveau IN ('quasi_certain', 'possible')),
    criteres    jsonb NOT NULL DEFAULT '[]',
    portee      text NOT NULL CONSTRAINT doublon_potentiel_portee_valide
                    CHECK (portee IN ('plateforme', 'ecole')),
    ecole_id    uuid REFERENCES ecole (id) ON DELETE RESTRICT,
    statut      text NOT NULL DEFAULT 'a_examiner' CONSTRAINT doublon_potentiel_statut_valide
                    CHECK (statut IN ('a_examiner', 'fusionne', 'ecarte')),
    examine_par uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    examine_le  timestamptz,
    -- (A, B) et (B, A) seraient deux lignes : une paire écartée reviendrait sous l'autre forme.
    CONSTRAINT doublon_potentiel_paire_ordonnee CHECK (eleve_a_id < eleve_b_id),
    CONSTRAINT doublon_potentiel_portee_coherente CHECK ((portee = 'ecole') = (ecole_id IS NOT NULL)),
    CONSTRAINT doublon_potentiel_examen_coherent CHECK (
        (statut = 'a_examiner') = (examine_le IS NULL)
        AND (examine_le IS NULL) = (examine_par IS NULL))
);
SELECT outil_preparer_table('doublon_potentiel');
CREATE UNIQUE INDEX doublon_potentiel_paire_unique
    ON doublon_potentiel (eleve_a_id, eleve_b_id, ecole_id) NULLS NOT DISTINCT
    WHERE deleted_at IS NULL;

CREATE TABLE fusion_eleve (
    id                   uuid PRIMARY KEY,
    eleve_garde_id       uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    eleve_fusionne_id    uuid NOT NULL REFERENCES eleve (id) ON DELETE RESTRICT,
    doublon_potentiel_id uuid REFERENCES doublon_potentiel (id) ON DELETE RESTRICT,
    portee               text NOT NULL CONSTRAINT fusion_eleve_portee_valide
                             CHECK (portee IN ('plateforme', 'ecole')),
    ecole_id             uuid REFERENCES ecole (id) ON DELETE RESTRICT,
    valeurs_choisies     jsonb NOT NULL DEFAULT '{}',
    elements_rattaches   jsonb NOT NULL DEFAULT '{}',
    realisee_par         uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    realisee_le          timestamptz NOT NULL DEFAULT now(),
    statut               text NOT NULL DEFAULT 'active' CONSTRAINT fusion_eleve_statut_valide
                             CHECK (statut IN ('active', 'annulee')),
    annulee_par          uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    annulee_le           timestamptz,
    motif_annulation     text,
    CONSTRAINT fusion_eleve_fiches_distinctes CHECK (eleve_garde_id <> eleve_fusionne_id),
    CONSTRAINT fusion_eleve_portee_coherente CHECK ((portee = 'ecole') = (ecole_id IS NOT NULL)),
    CONSTRAINT fusion_eleve_annulation_coherente CHECK (
        (statut = 'annulee') = (annulee_le IS NOT NULL)
        AND (annulee_le IS NULL) = (annulee_par IS NULL))
);
SELECT outil_preparer_table('fusion_eleve');
CREATE UNIQUE INDEX fusion_eleve_fusionne_unique ON fusion_eleve (eleve_fusionne_id)
    WHERE statut = 'active' AND deleted_at IS NULL;

-- Aucune inscription nouvelle (ou déplacée) sur une fiche fusionnée.
CREATE FUNCTION inscription_eleve_actif() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF (TG_OP = 'INSERT' OR NEW.eleve_id <> OLD.eleve_id)
       AND EXISTS (SELECT 1 FROM eleve WHERE id = NEW.eleve_id AND fusionnee_dans_id IS NOT NULL) THEN
        RAISE EXCEPTION 'ELEVE_FUSIONNE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER inscription_eleve BEFORE INSERT OR UPDATE ON inscription
    FOR EACH ROW EXECUTE FUNCTION inscription_eleve_actif();

-- Une année clôturée ne change plus. Seule exception : une fusion (réglage `pigment.fusion`,
-- posé par le cœur pour sa transaction seulement) peut y changer l'élève d'une ligne ou la
-- marquer supprimée ; toute autre colonne modifiée reste refusée.
CREATE OR REPLACE FUNCTION outil_annee_ouverte() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    s text;
    communes text[] := ARRAY['eleve_id', 'deleted_at', 'version', 'updated_at', 'modifie_par', 'appareil_id'];
BEGIN
    SELECT statut INTO s FROM annee_scolaire WHERE id = NEW.annee_scolaire_id FOR SHARE;
    IF s = 'cloturee' THEN
        IF TG_OP = 'UPDATE'
           AND current_setting('pigment.fusion', true) = 'on'
           AND (to_jsonb(NEW) - communes) = (to_jsonb(OLD) - communes) THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'ANNEE_CLOTUREE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
