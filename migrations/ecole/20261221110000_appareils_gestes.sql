-- Tranche T3, sous-étape Y3 : appareils, sessions, gestes (T17, D38, D173, D174 ; D-026).
-- Propre au serveur d'école ; rien ne circule (portée locale, pas de journal).

-- La clé d'un appareil inscrit, en empreinte seulement. Une seule par appareil.
CREATE TABLE cle_appareil (
    appareil_id uuid PRIMARY KEY REFERENCES appareil (id) ON DELETE RESTRICT,
    empreinte   text NOT NULL CONSTRAINT cle_appareil_empreinte_valide CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    creee_le    timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX cle_appareil_empreinte_unique ON cle_appareil (empreinte);

-- Une personne connectée sur un appareil (30 jours, D-026 point 2).
CREATE TABLE session_appareil (
    id             uuid PRIMARY KEY,
    appareil_id    uuid NOT NULL REFERENCES appareil (id) ON DELETE RESTRICT,
    utilisateur_id uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    empreinte      text NOT NULL CONSTRAINT session_appareil_empreinte_valide CHECK (empreinte ~ '^[0-9a-f]{64}$'),
    ouverte_le     timestamptz NOT NULL DEFAULT now(),
    expire_le      timestamptz NOT NULL,
    fermee_le      timestamptz,
    CONSTRAINT session_appareil_dates_coherentes CHECK (expire_le > ouverte_le)
);
CREATE UNIQUE INDEX session_appareil_empreinte_unique ON session_appareil (empreinte);

-- Ce que le serveur sait d'un appareil entre deux synchronisations (D174).
CREATE TABLE etat_appareil (
    appareil_id            uuid PRIMARY KEY REFERENCES appareil (id) ON DELETE RESTRICT,
    vu_le                  timestamptz NOT NULL DEFAULT now(),
    ecart_horloge_secondes integer NOT NULL DEFAULT 0
);

-- La marque d'un geste appliqué, posée dans la transaction du service qui l'applique : un
-- geste renvoyé ne passe jamais deux fois. `txid` reconnaît la même transaction.
CREATE TABLE geste_marque (
    cle  uuid PRIMARY KEY,
    txid bigint NOT NULL DEFAULT txid_current()
);

-- Chaque geste reçu et ce qu'il est devenu (T17 : un refus est gardé avec son motif).
CREATE TABLE geste_recu (
    cle                    uuid PRIMARY KEY,
    appareil_id            uuid NOT NULL REFERENCES appareil (id) ON DELETE RESTRICT,
    utilisateur_id         uuid NOT NULL REFERENCES utilisateur (id) ON DELETE RESTRICT,
    nature                 text NOT NULL CONSTRAINT geste_recu_nature_non_vide CHECK (btrim(nature) <> ''),
    contenu                jsonb NOT NULL,
    fait_le                timestamptz NOT NULL,
    recu_le                timestamptz NOT NULL DEFAULT now(),
    ecart_horloge_secondes integer NOT NULL DEFAULT 0,
    statut                 text NOT NULL CONSTRAINT geste_recu_statut_valide
                               CHECK (statut IN ('applique', 'refuse', 'conflit', 'force', 'abandonne')),
    code                   text,
    message                text,
    resultat               jsonb,
    resolu_par             uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    resolu_le              timestamptz,
    CONSTRAINT geste_recu_resolution_coherente CHECK (
        (statut IN ('force', 'abandonne')) = (resolu_par IS NOT NULL AND resolu_le IS NOT NULL))
);
CREATE INDEX geste_recu_en_conflit ON geste_recu (recu_le) WHERE statut = 'conflit';
