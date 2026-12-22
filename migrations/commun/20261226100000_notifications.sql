-- Tranche T6 P4b : les messages automatiques (DATA_MODEL.md § 12 « Messages » ; D127, D130,
-- D131, D168, D169, D170 ; D-039). Un fait n'est dit qu'une fois (`message.sources`).

-- Au-delà, un envoi externe pas encore parti est abandonné (P5) ; la boîte le garde.
ALTER TABLE message ADD COLUMN perime_le timestamptz;
CREATE INDEX message_sources ON message USING gin (sources);

-- Un message automatique activé par l'école pour un événement (une règle par événement).
CREATE TABLE regle_notification (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    evenement         text NOT NULL CONSTRAINT regle_notification_evenement_valide CHECK (evenement IN (
                          'absence', 'retard', 'depart_anticipe', 'seuil_absences', 'recu_paiement',
                          'echeance_proche', 'impaye', 'bulletin_disponible', 'resultat_examen_blanc',
                          'seance_modifiee', 'sanction', 'demande_traitee')),
    destinataires     text NOT NULL DEFAULT 'contact_principal'
                          CONSTRAINT regle_notification_destinataires_valide
                          CHECK (destinataires IN ('contact_principal', 'tuteurs_avec_acces_portail')),
    canaux_externes   text[] NOT NULL DEFAULT '{}' CONSTRAINT regle_notification_canaux_externes_valide
                          CHECK (canaux_externes <@ ARRAY['sms', 'whatsapp', 'email']),
    -- Vide : `copie` si le texte tient dans un SMS, sinon `avis`.
    forme_externe     text CONSTRAINT regle_notification_forme_externe_valide
                          CHECK (forme_externe IN ('copie', 'avis')),
    regroupement      text NOT NULL DEFAULT 'immediat' CONSTRAINT regle_notification_regroupement_valide
                          CHECK (regroupement IN ('immediat', 'resume_quotidien')),
    heure_envoi       time,
    validite_heures   smallint CONSTRAINT regle_notification_validite_positive CHECK (validite_heures > 0),
    actif             boolean NOT NULL DEFAULT false,
    -- Les faits d'avant l'activation ne sont pas annoncés (pas de rafale le premier jour).
    actif_depuis      timestamptz,
    CONSTRAINT regle_notification_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT regle_notification_heure_coherente
        CHECK ((regroupement = 'resume_quotidien') = (heure_envoi IS NOT NULL)),
    CONSTRAINT regle_notification_activation_coherente CHECK (NOT actif OR actif_depuis IS NOT NULL),
    CONSTRAINT regle_notification_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('regle_notification');
SELECT outil_proteger_annee('regle_notification');
CREATE UNIQUE INDEX regle_notification_unique ON regle_notification (annee_scolaire_id, evenement)
    WHERE deleted_at IS NULL;

-- Le modèle de chaque canal d'une règle : du même canal et du même événement.
CREATE TABLE regle_notification_modele (
    id                    uuid PRIMARY KEY,
    ecole_id              uuid NOT NULL,
    annee_scolaire_id     uuid NOT NULL,
    regle_notification_id uuid NOT NULL,
    canal                 text NOT NULL CONSTRAINT regle_notification_modele_canal_valide
                              CHECK (canal IN ('portail', 'sms', 'whatsapp', 'email')),
    modele_message_id     uuid NOT NULL,
    CONSTRAINT regle_notification_modele_regle_fk
        FOREIGN KEY (regle_notification_id, ecole_id, annee_scolaire_id)
        REFERENCES regle_notification (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT regle_notification_modele_modele_fk FOREIGN KEY (modele_message_id, ecole_id)
        REFERENCES modele_message (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('regle_notification_modele');
SELECT outil_proteger_annee('regle_notification_modele');
CREATE UNIQUE INDEX regle_notification_modele_unique ON regle_notification_modele
    (regle_notification_id, canal) WHERE deleted_at IS NULL;

CREATE FUNCTION regle_notification_modele_controler() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM modele_message m JOIN regle_notification r
                     ON r.id = NEW.regle_notification_id
                    WHERE m.id = NEW.modele_message_id AND m.canal = NEW.canal
                      AND m.evenement = r.evenement) THEN
        RAISE EXCEPTION 'MODELE_INCOMPATIBLE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER regle_notification_modele_controler BEFORE INSERT OR UPDATE ON regle_notification_modele
    FOR EACH ROW EXECUTE FUNCTION regle_notification_modele_controler();
