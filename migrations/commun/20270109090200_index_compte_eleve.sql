-- Relance des mesures (D-055) : le compte d'un élève lit tous ses frais de l'année, annulés
-- compris ; l'index `frais_du_actif_unique` ne couvre que les actifs. Sans cet index, les
-- impayés d'une école de 5 400 élèves parcouraient la table entière pour chaque élève en retard.
CREATE INDEX frais_du_eleve_annee ON frais_du (eleve_id, annee_scolaire_id)
    WHERE deleted_at IS NULL;
