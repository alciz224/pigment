-- Tranche T6 P5 : l'envoi dehors, par le cloud (DATA_MODEL.md § 12 « Messages » ; D130,
-- D131, D136 ; D-040). L'école écrit ses messages ; le cloud seul parle aux fournisseurs,
-- écrit les lignes d'envoi et le crédit, qui descendent vers l'école (D39).

-- La plage de silence de l'école (D131 : « 20 h – 7 h par défaut », réglable). Sans ligne,
-- la plage par défaut vaut.
CREATE TABLE reglage_messages (
    id            uuid PRIMARY KEY,
    ecole_id      uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    silence_debut time NOT NULL DEFAULT '20:00',
    silence_fin   time NOT NULL DEFAULT '07:00',
    CONSTRAINT reglage_messages_silence_coherent CHECK (silence_debut <> silence_fin)
);
SELECT outil_preparer_table('reglage_messages');
CREATE UNIQUE INDEX reglage_messages_unique ON reglage_messages (ecole_id) WHERE deleted_at IS NULL;

-- Un envoi dehors : une ligne par destinataire et par canal essayé. Le canal suivant ne
-- s'ouvre qu'après l'échec du précédent (on ne paie pas deux fois pour dire une chose).
CREATE TABLE envoi_message (
    id                      uuid PRIMARY KEY,
    ecole_id                uuid NOT NULL,
    annee_scolaire_id       uuid NOT NULL,
    destinataire_message_id uuid NOT NULL,
    canal                   text NOT NULL CONSTRAINT envoi_message_canal_valide
                                CHECK (canal IN ('sms', 'whatsapp', 'email')),
    statut                  text NOT NULL DEFAULT 'en_attente' CONSTRAINT envoi_message_statut_valide
                                CHECK (statut IN ('en_attente', 'envoye', 'delivre', 'lu', 'echec',
                                                  'abandonne')),
    adresse                 text NOT NULL CONSTRAINT envoi_message_adresse_non_vide
                                CHECK (btrim(adresse) <> ''),
    -- Essais refusés pour une panne passagère ; au-delà de trois, l'envoi échoue.
    tentatives              smallint NOT NULL DEFAULT 0 CONSTRAINT envoi_message_tentatives_valide
                                CHECK (tentatives BETWEEN 0 AND 3),
    unites                  integer CONSTRAINT envoi_message_unites_positif CHECK (unites > 0),
    reference_fournisseur   text,
    erreur                  text,
    horodatage              timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT envoi_message_destinataire_fk
        FOREIGN KEY (destinataire_message_id, ecole_id, annee_scolaire_id)
        REFERENCES destinataire_message (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT envoi_message_parti_coherent
        CHECK ((statut IN ('envoye', 'delivre', 'lu')) = (unites IS NOT NULL)),
    CONSTRAINT envoi_message_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('envoi_message');
SELECT outil_proteger_annee('envoi_message');
CREATE UNIQUE INDEX envoi_message_unique ON envoi_message (destinataire_message_id, canal)
    WHERE deleted_at IS NULL;
-- Un seul envoi vivant (en attente ou parti) par destinataire.
CREATE UNIQUE INDEX envoi_message_un_seul_vivant ON envoi_message (destinataire_message_id)
    WHERE deleted_at IS NULL AND statut NOT IN ('echec', 'abandonne');

-- Un envoi parti ne revient pas en arrière ; un échec ou un abandon est définitif.
CREATE FUNCTION envoi_message_controler() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    rang_ancien int := array_position(ARRAY['en_attente', 'envoye', 'delivre', 'lu'], OLD.statut);
    rang_nouveau int := array_position(ARRAY['en_attente', 'envoye', 'delivre', 'lu'], NEW.statut);
BEGIN
    IF OLD.statut IN ('echec', 'abandonne') AND NEW.statut IS DISTINCT FROM OLD.statut THEN
        RAISE EXCEPTION 'ENVOI_CLOS' USING ERRCODE = 'P0001';
    END IF;
    IF rang_ancien > 1 AND (rang_nouveau IS NULL OR rang_nouveau < rang_ancien) THEN
        RAISE EXCEPTION 'ENVOI_DEJA_PARTI' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.destinataire_message_id, NEW.canal) IS DISTINCT FROM (OLD.destinataire_message_id, OLD.canal)
       OR (OLD.unites IS NOT NULL AND NEW.unites IS DISTINCT FROM OLD.unites) THEN
        RAISE EXCEPTION 'ENVOI_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER envoi_message_controler BEFORE UPDATE ON envoi_message
    FOR EACH ROW EXECUTE FUNCTION envoi_message_controler();

-- Le crédit de messages d'une école qui envoie par la plateforme (D130). Le solde n'est
-- jamais stocké : il s'additionne.
CREATE TABLE mouvement_credit (
    id               uuid PRIMARY KEY,
    ecole_id         uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    canal            text NOT NULL CONSTRAINT mouvement_credit_canal_valide
                         CHECK (canal IN ('sms', 'whatsapp', 'email')),
    type             text NOT NULL CONSTRAINT mouvement_credit_type_valide
                         CHECK (type IN ('achat', 'consommation', 'ajustement')),
    unites           integer NOT NULL,
    montant_gnf      bigint CONSTRAINT mouvement_credit_montant_positif CHECK (montant_gnf >= 0),
    reference        text,
    envoi_message_id uuid,
    le               timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT mouvement_credit_envoi_fk FOREIGN KEY (envoi_message_id, ecole_id)
        REFERENCES envoi_message (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT mouvement_credit_sens_coherent CHECK (
        (type = 'achat' AND unites > 0 AND envoi_message_id IS NULL)
        OR (type = 'consommation' AND unites < 0 AND envoi_message_id IS NOT NULL
            AND montant_gnf IS NULL)
        OR (type = 'ajustement' AND unites <> 0 AND envoi_message_id IS NULL))
);
SELECT outil_preparer_table('mouvement_credit');
-- Un envoi n'est débité qu'une fois.
CREATE UNIQUE INDEX mouvement_credit_envoi_unique ON mouvement_credit (envoi_message_id)
    WHERE envoi_message_id IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX mouvement_credit_ecole ON mouvement_credit (ecole_id, canal);
