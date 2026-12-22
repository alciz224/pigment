-- Tranche T6, sous-étape P3 : demandes du portail et réponses de l'école
-- (DATA_MODEL.md § 12 « Mise en œuvre de P3 » ; D78, D79 ; D-034, D-036).

-- Pour que les demandes visent une absence de la même école.
ALTER TABLE absence ADD CONSTRAINT absence_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id);

-- Ce qu'un parent demande à l'école depuis son portail. Écrite au cloud, par lui seul ; le
-- parent ne la modifie plus, sauf pour la retirer tant qu'elle n'est pas traitée.
CREATE TABLE demande_portail (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    inscription_id    uuid NOT NULL,
    -- La fiche par laquelle le parent agit : l'école sait ainsi qui demande.
    tuteur_id         uuid NOT NULL,
    -- Sans clé étrangère, comme dans la référence : le compte sert dans plusieurs écoles.
    auteur_id         uuid NOT NULL,
    type              text NOT NULL CONSTRAINT demande_portail_type_valide CHECK (type IN
                          ('justification_absence', 'modification_contact', 'recours_sanction', 'message')),
    absence_id        uuid,
    -- Les sanctions arrivent avec T7 : la colonne les attend, sans clé étrangère.
    sanction_id       uuid,
    -- Le motif que le parent propose pour l'absence (code national).
    motif_absence_id  uuid REFERENCES motif_absence (id) ON DELETE RESTRICT,
    -- Le nouveau numéro proposé, déjà au format international.
    telephone_propose text CONSTRAINT demande_portail_telephone_propose_format
                          CHECK (telephone_propose ~ '^\+224[0-9]{9}$'),
    contenu           text NOT NULL DEFAULT ''
                          CONSTRAINT demande_portail_contenu_valide CHECK (length(contenu) <= 2000),
    envoyee_le        timestamptz NOT NULL,
    retiree_le        timestamptz,
    CONSTRAINT demande_portail_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id),
    CONSTRAINT demande_portail_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT demande_portail_tuteur_fk FOREIGN KEY (tuteur_id, ecole_id)
        REFERENCES tuteur (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT demande_portail_absence_fk FOREIGN KEY (absence_id, ecole_id, annee_scolaire_id)
        REFERENCES absence (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT demande_portail_type_coherent CHECK (
        (type = 'justification_absence') = (absence_id IS NOT NULL)
        AND (type = 'recours_sanction') = (sanction_id IS NOT NULL)
        AND (type = 'modification_contact') = (telephone_propose IS NOT NULL)
        AND (motif_absence_id IS NULL OR type = 'justification_absence')
        AND (type <> 'message' OR btrim(contenu) <> ''))
);
SELECT outil_preparer_table('demande_portail');
SELECT outil_proteger_annee('demande_portail');
CREATE INDEX demande_portail_inscription ON demande_portail (inscription_id) WHERE deleted_at IS NULL;
CREATE INDEX demande_portail_auteur ON demande_portail (auteur_id, envoyee_le) WHERE deleted_at IS NULL;

-- La réponse de l'école, écrite par elle seule (D-036) : une par demande.
CREATE TABLE reponse_demande (
    id                 uuid PRIMARY KEY,
    ecole_id           uuid NOT NULL,
    annee_scolaire_id  uuid NOT NULL,
    demande_portail_id uuid NOT NULL,
    statut             text NOT NULL CONSTRAINT reponse_demande_statut_valide
                           CHECK (statut IN ('prise_en_charge', 'acceptee', 'refusee')),
    reponse            text CONSTRAINT reponse_demande_reponse_valide CHECK (length(reponse) <= 2000),
    -- Vrai si l'acceptation a aussi appliqué le changement (absence justifiée, téléphone).
    appliquee          boolean NOT NULL DEFAULT false,
    traitee_par        uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    traitee_le         timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT reponse_demande_demande_fk FOREIGN KEY (demande_portail_id, ecole_id, annee_scolaire_id)
        REFERENCES demande_portail (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT reponse_demande_refus_motive CHECK (
        statut <> 'refusee' OR btrim(coalesce(reponse, '')) <> ''),
    CONSTRAINT reponse_demande_application_coherente CHECK (NOT appliquee OR statut = 'acceptee')
);
SELECT outil_preparer_table('reponse_demande');
SELECT outil_proteger_annee('reponse_demande');
CREATE UNIQUE INDEX reponse_demande_unique ON reponse_demande (demande_portail_id)
    WHERE deleted_at IS NULL;

-- Une réponse définitive ne revient pas en arrière (pas d'écrasement d'historique).
CREATE FUNCTION reponse_demande_controler() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.statut IN ('acceptee', 'refusee') THEN
        RAISE EXCEPTION 'DEMANDE_DEJA_TRAITEE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER reponse_demande_controler BEFORE UPDATE ON reponse_demande
    FOR EACH ROW EXECUTE FUNCTION reponse_demande_controler();
