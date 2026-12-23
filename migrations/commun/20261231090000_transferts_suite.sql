-- Transferts entre écoles, deuxième partie (T7 TR2a, D-044 points 5 à 7, D-046).
-- Deux tables écrites au cloud (D39 : il n'écrit que ses propres lignes) : l'accusé de
-- réception, qui descend vers l'école d'origine, et le contrôle du dossier, qui descend vers
-- l'école d'accueil. L'origine n'y lit rien de l'accueil.

CREATE TABLE accuse_transfert (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    transfert_id      uuid NOT NULL,
    recu_le           date NOT NULL,
    -- L'origine avait annulé l'exeat (hors ligne) quand l'élève a été reçu ailleurs.
    malgre_annulation boolean NOT NULL DEFAULT false,
    CONSTRAINT accuse_transfert_transfert_fk FOREIGN KEY (transfert_id, ecole_id)
        REFERENCES transfert (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT accuse_transfert_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('accuse_transfert');
CREATE UNIQUE INDEX accuse_transfert_unique ON accuse_transfert (transfert_id)
    WHERE deleted_at IS NULL;

CREATE TABLE controle_transfert (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    transfert_recu_id uuid NOT NULL,
    -- Faux : une note du dossier n'est pas (ou plus) à l'origine.
    conforme          boolean NOT NULL,
    -- Les écarts trouvés, pour la direction de l'accueil.
    ecarts            jsonb NOT NULL DEFAULT '[]',
    annule_a_l_origine boolean NOT NULL DEFAULT false,
    CONSTRAINT controle_transfert_recu_fk FOREIGN KEY (transfert_recu_id, ecole_id)
        REFERENCES transfert_recu (id, ecole_id) ON DELETE RESTRICT,
    CONSTRAINT controle_transfert_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('controle_transfert');
CREATE UNIQUE INDEX controle_transfert_unique ON controle_transfert (transfert_recu_id)
    WHERE deleted_at IS NULL;

-- Un exeat reçu ailleurs ne s'annule plus (D26).
CREATE FUNCTION transfert_garder_recu() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.statut = 'annule' AND OLD.statut = 'emis'
       AND EXISTS (SELECT 1 FROM accuse_transfert a WHERE a.transfert_id = NEW.id
                     AND a.deleted_at IS NULL) THEN
        RAISE EXCEPTION 'TRANSFERT_DEJA_RECU' USING ERRCODE = 'P0001';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER transfert_recu_ailleurs BEFORE UPDATE ON transfert
    FOR EACH ROW EXECUTE FUNCTION transfert_garder_recu();
