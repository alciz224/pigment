-- Tranche T6 P4a : les messages de l'école (DATA_MODEL.md § 12 « Messages » ; D125 à D132,
-- D168, D170 ; D-038). La boîte de réception sert toujours ; SMS, WhatsApp et e-mail ne font
-- que prévenir (D132). L'envoi externe est l'affaire du cloud (P5).

-- Coordonnées et préférences de message du tuteur (D131, section 8).
ALTER TABLE tuteur
    ADD COLUMN email text CONSTRAINT tuteur_email_format
        CHECK (email ~ '^[^@[:space:]]+@[^@[:space:]]+\.[^@[:space:]]+$'),
    ADD COLUMN whatsapp text CONSTRAINT tuteur_whatsapp_format CHECK (whatsapp ~ '^\+224[0-9]{9}$'),
    ADD COLUMN canal_prefere text NOT NULL DEFAULT 'sms' CONSTRAINT tuteur_canal_prefere_valide
        CHECK (canal_prefere IN ('sms', 'whatsapp', 'email')),
    ADD COLUMN consentement_whatsapp boolean NOT NULL DEFAULT false,
    ADD COLUMN refuse_messages_automatiques boolean NOT NULL DEFAULT false;

-- Les canaux externes de l'école (D126) : la boîte de réception ne se règle pas.
CREATE TABLE configuration_canal (
    id             uuid PRIMARY KEY,
    ecole_id       uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    canal          text NOT NULL CONSTRAINT configuration_canal_canal_valide
                       CHECK (canal IN ('sms', 'whatsapp', 'email')),
    mode           text NOT NULL CONSTRAINT configuration_canal_mode_valide
                       CHECK (mode IN ('plateforme', 'compte_ecole')),
    nom_expediteur text CONSTRAINT configuration_canal_nom_expediteur_non_vide
                       CHECK (btrim(nom_expediteur) <> ''),
    actif          boolean NOT NULL DEFAULT true,
    -- Un SMS sans nom d'expéditeur arrive d'un numéro inconnu, et se jette.
    CONSTRAINT configuration_canal_expediteur_requis
        CHECK (canal <> 'sms' OR mode <> 'plateforme' OR nom_expediteur IS NOT NULL),
    -- Un nom d'expéditeur SMS tient en 11 lettres ou chiffres (norme des opérateurs).
    CONSTRAINT configuration_canal_expediteur_sms_format
        CHECK (canal <> 'sms' OR nom_expediteur IS NULL OR nom_expediteur ~ '^[A-Za-z0-9 ]{1,11}$')
);
SELECT outil_preparer_table('configuration_canal');
CREATE UNIQUE INDEX configuration_canal_unique ON configuration_canal (ecole_id, canal)
    WHERE deleted_at IS NULL;

-- Les modèles de message de l'école (D127, D170) : un nom pour les retrouver.
CREATE TABLE modele_message (
    id         uuid PRIMARY KEY,
    ecole_id   uuid NOT NULL REFERENCES ecole (id) ON DELETE RESTRICT,
    nom        text NOT NULL CONSTRAINT modele_message_nom_non_vide CHECK (btrim(nom) <> ''),
    evenement  text CONSTRAINT modele_message_evenement_valide CHECK (evenement IN (
                   'absence', 'retard', 'depart_anticipe', 'seuil_absences', 'recu_paiement',
                   'echeance_proche', 'impaye', 'bulletin_disponible', 'resultat_examen_blanc',
                   'seance_modifiee', 'sanction', 'demande_traitee')),
    canal      text NOT NULL CONSTRAINT modele_message_canal_valide
                   CHECK (canal IN ('portail', 'sms', 'whatsapp', 'email')),
    objet      text CONSTRAINT modele_message_objet_non_vide CHECK (btrim(objet) <> ''),
    contenu    text NOT NULL CONSTRAINT modele_message_contenu_non_vide CHECK (btrim(contenu) <> ''),
    actif      boolean NOT NULL DEFAULT true,
    CONSTRAINT modele_message_contenu_longueur CHECK (char_length(contenu) <= 2000),
    -- Un e-mail ou un message du portail sans objet ne se retrouve pas dans une liste.
    CONSTRAINT modele_message_objet_requis CHECK (canal NOT IN ('portail', 'email') OR objet IS NOT NULL),
    CONSTRAINT modele_message_id_ecole_unique UNIQUE (id, ecole_id)
);
SELECT outil_preparer_table('modele_message');
CREATE UNIQUE INDEX modele_message_nom_unique ON modele_message (ecole_id, lower(nom), canal)
    WHERE deleted_at IS NULL;

-- Un message : écrit, il est déposé tout de suite chez chaque destinataire (pas de brouillon).
CREATE TABLE message (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    origine           text NOT NULL CONSTRAINT message_origine_valide
                          CHECK (origine IN ('manuel', 'automatique')),
    evenement         text CONSTRAINT message_evenement_valide CHECK (evenement IN (
                          'absence', 'retard', 'depart_anticipe', 'seuil_absences', 'recu_paiement',
                          'echeance_proche', 'impaye', 'bulletin_disponible', 'resultat_examen_blanc',
                          'seance_modifiee', 'sanction', 'demande_traitee')),
    auteur_id         uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    public            text NOT NULL CONSTRAINT message_public_valide CHECK (public IN (
                          'tuteurs_eleve', 'classe', 'niveau', 'cycle', 'ecole', 'enseignants',
                          'personnel')),
    inscription_id    uuid,
    classe_id         uuid,
    niveau_id         uuid REFERENCES niveau (id) ON DELETE RESTRICT,
    cycle_id          uuid,
    contact_principal_seulement boolean NOT NULL DEFAULT false,
    objet             text CONSTRAINT message_objet_non_vide CHECK (btrim(objet) <> ''),
    contenu           text NOT NULL CONSTRAINT message_contenu_non_vide CHECK (btrim(contenu) <> ''),
    canaux_externes   text[] NOT NULL DEFAULT '{}' CONSTRAINT message_canaux_externes_valide
                          CHECK (canaux_externes <@ ARRAY['sms', 'whatsapp', 'email']),
    forme_externe     text NOT NULL DEFAULT 'copie' CONSTRAINT message_forme_externe_valide
                          CHECK (forme_externe IN ('copie', 'avis')),
    programme_pour    timestamptz,
    statut            text NOT NULL DEFAULT 'en_file' CONSTRAINT message_statut_valide
                          CHECK (statut IN ('en_file', 'traite', 'annule')),
    textes_externes   jsonb,
    sources           text[] NOT NULL DEFAULT '{}',
    annule_le         timestamptz,
    annule_par        uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    CONSTRAINT message_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT message_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT message_classe_fk FOREIGN KEY (classe_id, ecole_id, annee_scolaire_id)
        REFERENCES classe (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT message_cycle_fk FOREIGN KEY (ecole_id, cycle_id)
        REFERENCES ecole_cycle (ecole_id, cycle_id) ON DELETE RESTRICT,
    CONSTRAINT message_contenu_longueur CHECK (char_length(contenu) <= 2000),
    -- Le public dit quelle cible est donnée, et seulement celle-là.
    CONSTRAINT message_cible_coherente CHECK (
        (public = 'tuteurs_eleve') = (inscription_id IS NOT NULL)
        AND (public = 'classe') = (classe_id IS NOT NULL)
        AND (public = 'niveau') = (niveau_id IS NOT NULL)
        AND (public = 'cycle') = (cycle_id IS NOT NULL)),
    -- Manuel : un auteur. Automatique : un événement, ses faits, un seul élève (section 17).
    CONSTRAINT message_origine_coherente CHECK (
        (origine = 'manuel' AND auteur_id IS NOT NULL AND evenement IS NULL)
        OR (origine = 'automatique' AND evenement IS NOT NULL AND cardinality(sources) > 0
            AND public = 'tuteurs_eleve')),
    CONSTRAINT message_annulation_coherente CHECK ((statut = 'annule') = (annule_le IS NOT NULL)),
    CONSTRAINT message_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('message');
SELECT outil_proteger_annee('message');
CREATE INDEX message_annee ON message (annee_scolaire_id, statut);

-- Un message écrit ne change plus ; il s'annule, et un message annulé ne revit pas.
CREATE FUNCTION message_controler() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.statut = 'annule' THEN
        RAISE EXCEPTION 'MESSAGE_ANNULE' USING ERRCODE = 'P0001';
    END IF;
    IF (NEW.origine, NEW.evenement, NEW.auteur_id, NEW.public, NEW.inscription_id, NEW.classe_id,
        NEW.niveau_id, NEW.cycle_id, NEW.objet, NEW.contenu, NEW.canaux_externes,
        NEW.forme_externe, NEW.textes_externes, NEW.sources, NEW.contact_principal_seulement)
       IS DISTINCT FROM
       (OLD.origine, OLD.evenement, OLD.auteur_id, OLD.public, OLD.inscription_id, OLD.classe_id,
        OLD.niveau_id, OLD.cycle_id, OLD.objet, OLD.contenu, OLD.canaux_externes,
        OLD.forme_externe, OLD.textes_externes, OLD.sources, OLD.contact_principal_seulement) THEN
        RAISE EXCEPTION 'MESSAGE_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER message_controler BEFORE UPDATE ON message
    FOR EACH ROW EXECUTE FUNCTION message_controler();

-- Qui reçoit : figé à l'écriture (un élève qui change de classe ne perd ni ne gagne rien).
-- Le personnel marque ici sa lecture (serveur d'école) ; les familles au cloud (lecture_message).
CREATE TABLE destinataire_message (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    message_id        uuid NOT NULL,
    tuteur_id         uuid,
    enseignant_id     uuid,
    utilisateur_id    uuid REFERENCES utilisateur (id) ON DELETE RESTRICT,
    inscription_id    uuid,
    adresse           text,
    lu_le             timestamptz,
    CONSTRAINT destinataire_message_message_fk FOREIGN KEY (message_id, ecole_id, annee_scolaire_id)
        REFERENCES message (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT destinataire_message_tuteur_fk FOREIGN KEY (tuteur_id, ecole_id)
        REFERENCES tuteur (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT destinataire_message_enseignant_fk FOREIGN KEY (enseignant_id, ecole_id)
        REFERENCES enseignant (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT destinataire_message_inscription_fk FOREIGN KEY (inscription_id, ecole_id, annee_scolaire_id)
        REFERENCES inscription (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT,
    CONSTRAINT destinataire_message_un_seul CHECK (num_nonnulls(tuteur_id, enseignant_id, utilisateur_id) = 1),
    CONSTRAINT destinataire_message_lecture_personnel CHECK (lu_le IS NULL OR tuteur_id IS NULL),
    CONSTRAINT destinataire_message_id_ecole_unique UNIQUE (id, ecole_id, annee_scolaire_id)
);
SELECT outil_preparer_table('destinataire_message');
SELECT outil_proteger_annee('destinataire_message');
CREATE UNIQUE INDEX destinataire_message_unique ON destinataire_message
    (message_id, tuteur_id, enseignant_id, utilisateur_id, inscription_id) NULLS NOT DISTINCT
    WHERE deleted_at IS NULL;
CREATE INDEX destinataire_message_tuteur ON destinataire_message (tuteur_id) WHERE tuteur_id IS NOT NULL;
CREATE INDEX destinataire_message_utilisateur ON destinataire_message (utilisateur_id)
    WHERE utilisateur_id IS NOT NULL;
CREATE INDEX destinataire_message_enseignant ON destinataire_message (enseignant_id)
    WHERE enseignant_id IS NOT NULL;

CREATE FUNCTION destinataire_message_figer() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.message_id, NEW.tuteur_id, NEW.enseignant_id, NEW.utilisateur_id, NEW.inscription_id,
        NEW.adresse) IS DISTINCT FROM
       (OLD.message_id, OLD.tuteur_id, OLD.enseignant_id, OLD.utilisateur_id, OLD.inscription_id,
        OLD.adresse) THEN
        RAISE EXCEPTION 'DESTINATAIRE_FIGE' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER destinataire_message_figer BEFORE UPDATE ON destinataire_message
    FOR EACH ROW EXECUTE FUNCTION destinataire_message_figer();

-- Lu dans le portail d'une famille : écrit au cloud, descend vers l'école (D-034 point 4).
CREATE TABLE lecture_message (
    id                      uuid PRIMARY KEY,
    ecole_id                uuid NOT NULL,
    annee_scolaire_id       uuid NOT NULL,
    destinataire_message_id uuid NOT NULL,
    -- Le compte qui a lu : sans clé, comme l'auteur d'une demande (il vit au cloud).
    lecteur_id              uuid NOT NULL,
    lu_le                   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT lecture_message_destinataire_fk
        FOREIGN KEY (destinataire_message_id, ecole_id, annee_scolaire_id)
        REFERENCES destinataire_message (id, ecole_id, annee_scolaire_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('lecture_message');
SELECT outil_proteger_annee('lecture_message');
CREATE UNIQUE INDEX lecture_message_unique ON lecture_message (destinataire_message_id)
    WHERE deleted_at IS NULL;
