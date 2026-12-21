-- Tranche T6, sous-étape P1 : clé publique de la plateforme, rattachement des comptes et
-- sa confirmation par le cloud (DATA_MODEL.md § 12 ; D77, D84 ; D-034 ; SERVICES.md P1).

-- Clé publique de la plateforme (référentiel national) : les écoles vérifient les QR de
-- liaison sans Internet. La graine reste au cloud (cle_privee_plateforme).
CREATE TABLE cle_plateforme (
    id           uuid PRIMARY KEY,
    cle_publique text NOT NULL CONSTRAINT cle_plateforme_cle_publique_format CHECK (cle_publique ~ '^[0-9a-f]{64}$'),
    actif        boolean NOT NULL DEFAULT true
);
SELECT outil_preparer_table('cle_plateforme');
CREATE UNIQUE INDEX cle_plateforme_active_unique ON cle_plateforme ((true))
    WHERE actif AND deleted_at IS NULL;

-- Rattachement d'un compte à une fiche de l'école (tuteur ou élève), fait au bureau.
CREATE TABLE rattachement_compte (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    cible                 text NOT NULL CONSTRAINT rattachement_compte_cible_valide CHECK (cible IN ('tuteur', 'eleve')),
    tuteur_id             uuid,
    eleve_id              uuid REFERENCES eleve (id) ON DELETE RESTRICT,
    -- Sans clé étrangère : le compte n'est peut-être pas encore arrivé à l'école.
    utilisateur_id        uuid,
    forme                 text NOT NULL CONSTRAINT rattachement_compte_forme_valide CHECK (forme IN ('qr', 'saisi', 'secours')),
    -- Le QR entier, ou le code court saisi ; vide pour un compte de secours.
    code                  text,
    statut                text NOT NULL DEFAULT 'en_attente'
                          CONSTRAINT rattachement_compte_statut_valide CHECK (statut IN ('en_attente', 'confirme', 'rejete', 'detache')),
    identite_verifiee_par uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    motif_rejet           text,
    traite_le             timestamptz,
    CONSTRAINT rattachement_compte_id_ecole_unique UNIQUE (id, ecole_id),
    CONSTRAINT rattachement_compte_tuteur_fk FOREIGN KEY (tuteur_id, ecole_id)
        REFERENCES tuteur (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT rattachement_compte_cible_coherente CHECK (
        (cible = 'tuteur' AND tuteur_id IS NOT NULL AND eleve_id IS NULL)
        OR (cible = 'eleve' AND eleve_id IS NOT NULL AND tuteur_id IS NULL)),
    CONSTRAINT rattachement_compte_forme_coherente CHECK (
        (forme = 'saisi' AND code IS NOT NULL)
        OR (forme = 'qr' AND code IS NOT NULL AND utilisateur_id IS NOT NULL)
        OR (forme = 'secours' AND code IS NULL AND utilisateur_id IS NOT NULL)),
    CONSTRAINT rattachement_compte_statut_coherent CHECK (
        (statut <> 'confirme' OR utilisateur_id IS NOT NULL)
        AND ((statut = 'rejete') = (motif_rejet IS NOT NULL))
        AND ((statut = 'en_attente') = (traite_le IS NULL)))
);
SELECT outil_preparer_table('rattachement_compte');
-- Une fiche n'a qu'un rattachement vivant (en attente ou confirmé).
CREATE UNIQUE INDEX rattachement_compte_tuteur_unique ON rattachement_compte (tuteur_id)
    WHERE statut IN ('en_attente', 'confirme') AND tuteur_id IS NOT NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX rattachement_compte_eleve_unique ON rattachement_compte (ecole_id, eleve_id)
    WHERE statut IN ('en_attente', 'confirme') AND eleve_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX rattachement_compte_en_attente ON rattachement_compte (ecole_id)
    WHERE statut = 'en_attente' AND deleted_at IS NULL;

-- La réponse du cloud à un rattachement en attente (écrite au cloud, D-034 ; SERVICES.md P1).
CREATE TABLE confirmation_rattachement (
    id                     uuid PRIMARY KEY,
    ecole_id               uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    rattachement_compte_id uuid NOT NULL,
    utilisateur_id         uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    resultat               text NOT NULL CONSTRAINT confirmation_rattachement_resultat_valide CHECK (resultat IN ('confirme', 'rejete')),
    motif                  text,
    CONSTRAINT confirmation_rattachement_fk FOREIGN KEY (rattachement_compte_id, ecole_id)
        REFERENCES rattachement_compte (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT confirmation_rattachement_coherente CHECK (
        (resultat = 'confirme' AND utilisateur_id IS NOT NULL AND motif IS NULL)
        OR (resultat = 'rejete' AND motif IS NOT NULL))
);
SELECT outil_preparer_table('confirmation_rattachement');
CREATE UNIQUE INDEX confirmation_rattachement_unique ON confirmation_rattachement (rattachement_compte_id)
    WHERE deleted_at IS NULL;
