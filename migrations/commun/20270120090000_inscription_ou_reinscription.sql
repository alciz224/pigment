-- Les frais demandés à tous (DATA_MODEL § 11, D63 ; D-098) : une école qui demande un frais
-- d'inscription ET un frais de réinscription n'attend pas les deux du même élève. Le premier est
-- pour qui arrive, le second pour qui était déjà dans l'école une année précédente.
CREATE FUNCTION frais_demande_a(type_id uuid, genre text, ecole uuid, eleve uuid, annee uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN genre NOT IN ('inscription', 'reinscription') THEN true
        ELSE (
            WITH ancien AS (
                SELECT EXISTS (
                    SELECT 1 FROM inscription i
                      JOIN annee_scolaire a ON a.id = i.annee_scolaire_id
                      JOIN annee_scolaire ici ON ici.id = annee
                     WHERE i.ecole_id = ecole AND i.eleve_id = eleve AND i.deleted_at IS NULL
                       AND a.date_debut < ici.date_debut) AS oui)
            SELECT CASE
                WHEN genre = 'reinscription' THEN ancien.oui
                -- Sans frais de réinscription chiffré, l'inscription se demande à tous, chaque année.
                ELSE NOT ancien.oui OR NOT EXISTS (
                    SELECT 1 FROM type_frais t JOIN tarif r ON r.type_frais_id = t.id
                     WHERE t.ecole_id = ecole AND t.categorie = 'reinscription' AND t.actif
                       AND t.obligatoire AND t.deleted_at IS NULL AND t.id <> type_id
                       AND r.annee_scolaire_id = annee AND r.deleted_at IS NULL)
            END FROM ancien)
    END
$$;
