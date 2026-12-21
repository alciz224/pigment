-- Tranche T3, sous-étape Y2 (D-025, point 3) : ce que le partenaire a confirmé avoir reçu
-- d'ici. Le fichier sur clé USB part de là, faute de pouvoir le lui demander.
ALTER TABLE etat_synchro
    ADD COLUMN dernier_accuse bigint NOT NULL DEFAULT 0
        CONSTRAINT etat_synchro_dernier_accuse_positif CHECK (dernier_accuse >= 0),
    ADD COLUMN accuse_le timestamptz;

-- Une table locale ne circule pas : elle n'a rien à faire dans le journal. Journalisée,
-- chaque accusé noté après un envoi devenait une modification de plus à envoyer, sans fin
-- (E-057).
DROP TRIGGER etat_synchro_journal ON etat_synchro;
DROP TRIGGER conflit_sync_journal ON conflit_sync;
