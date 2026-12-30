-- B48 (D-108) : les listes d'élèves importées depuis un fichier de l'école (Q5, D-027). On garde
-- le nom du fichier et qui est venu avec, pour le retrouver et pour revenir en arrière tant que
-- rien ne s'est passé (règle 140) ; jamais le fichier lui-même. Propre au serveur d'école : le
-- cloud reçoit les élèves et leurs inscriptions, pas la façon dont ils ont été saisis.
CREATE TABLE import_liste (
    id                uuid PRIMARY KEY,
    ecole_id          uuid NOT NULL,
    annee_scolaire_id uuid NOT NULL,
    nom_fichier       text NOT NULL
                          CONSTRAINT import_liste_nom_fichier_non_vide CHECK (btrim(nom_fichier) <> ''),
    -- La feuille du classeur ; vide pour un fichier CSV.
    feuille           text,
    CONSTRAINT import_liste_annee_fk FOREIGN KEY (annee_scolaire_id, ecole_id)
        REFERENCES annee_scolaire (id, ecole_id) ON DELETE RESTRICT
);
SELECT outil_preparer_table('import_liste');
DROP TRIGGER import_liste_journal ON import_liste;
CREATE INDEX import_liste_annee ON import_liste (ecole_id, annee_scolaire_id, created_at);

CREATE TABLE import_liste_eleve (
    inscription_id  uuid PRIMARY KEY REFERENCES inscription (id) ON DELETE RESTRICT,
    import_liste_id uuid NOT NULL REFERENCES import_liste (id) ON DELETE RESTRICT,
    -- Sa fiche est née avec cet import ; sinon c'est un élève que l'école connaissait.
    nouvel_eleve    boolean NOT NULL
);
CREATE INDEX import_liste_eleve_import ON import_liste_eleve (import_liste_id);
