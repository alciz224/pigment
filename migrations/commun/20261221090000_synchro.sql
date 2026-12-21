-- Tranche T3, sous-étape Y1 : synchronisation par paquets (D37, D38, D39 ; D-024).
-- Deux tables locales : chaque base garde ses propres traces et son propre état ; elles ne
-- circulent jamais.

-- Où en est la réception de chaque partenaire : le dernier numéro de son journal déjà
-- appliqué ici. L'école a un partenaire (le cloud, identifiant nul) ; le cloud, un par école.
CREATE TABLE etat_synchro (
    id            uuid PRIMARY KEY,
    partenaire_id uuid NOT NULL,
    dernier_recu  bigint NOT NULL DEFAULT 0 CONSTRAINT etat_synchro_dernier_recu_positif
                      CHECK (dernier_recu >= 0),
    recu_le       timestamptz
);
SELECT outil_preparer_table('etat_synchro');
CREATE UNIQUE INDEX etat_synchro_partenaire_unique ON etat_synchro (partenaire_id) WHERE deleted_at IS NULL;

-- Un désaccord trouvé en recevant (section 11 de la référence, « ConflitSync »).
CREATE TABLE conflit_sync (
    id                  uuid PRIMARY KEY,
    -- Qui envoyait : l'école (au cloud) ou le cloud (identifiant nul, à l'école).
    partenaire_id       uuid NOT NULL,
    -- L'appareil d'où vient la ligne, quand on le connaît (Y3 : téléphones).
    appareil_source_id  uuid,
    table_nom           text NOT NULL CONSTRAINT conflit_sync_table_nom_non_vide CHECK (btrim(table_nom) <> ''),
    ligne_id            uuid NOT NULL,
    motif               text NOT NULL CONSTRAINT conflit_sync_motif_valide
                            CHECK (motif IN ('version', 'unicite', 'sens', 'invalide')),
    version_envoyee     bigint,
    version_locale      bigint,
    donnees_envoyees    jsonb NOT NULL,
    -- Ce que le récepteur avait avant (écrasé ou gardé).
    donnees_locales     jsonb,
    -- en_attente : refusée, à trancher (table sensible), ou bloquée par une unicité qu'un lot
    -- suivant peut lever (elle est alors réessayée à chaque lot) ; levee : réessayée avec
    -- succès ; garde_recue : la reçue a gagné, trace seulement ; refusee : refus définitif
    -- (sens, valeur) ; garde_locale, garde_envoyee : tranché à la main (Y3).
    statut              text NOT NULL CONSTRAINT conflit_sync_statut_valide
                            CHECK (statut IN ('en_attente', 'levee', 'garde_recue', 'refusee',
                                              'garde_locale', 'garde_envoyee')),
    message             text,
    resolu_par          uuid,
    -- Sans auteur : levé seul (unicité réessayée).
    resolu_le           timestamptz,
    CONSTRAINT conflit_sync_resolution_coherente CHECK (resolu_par IS NULL OR resolu_le IS NOT NULL)
);
SELECT outil_preparer_table('conflit_sync');
CREATE INDEX conflit_sync_en_attente ON conflit_sync (partenaire_id, motif) WHERE statut = 'en_attente';
