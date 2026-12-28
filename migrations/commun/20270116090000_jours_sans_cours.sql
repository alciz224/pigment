-- B33 (D-092) : « Jours sans cours ».

-- Plusieurs déclarations peuvent couvrir le même jour (une inondation pendant les vacances) :
-- la plus précise l'explique (référence § 14, ce_qui_couvre). Avant, c'était la première
-- commencée. Ce qui est fermé ne change pas, seulement le libellé rendu.
CREATE OR REPLACE FUNCTION pas_de_cours(classe uuid, jour date, demi text) RETURNS text
LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT 'Jour de repos'
           FROM classe c JOIN annee_scolaire a ON a.id = c.annee_scolaire_id
          WHERE c.id = classe AND extract(isodow FROM jour)::smallint = ANY (a.jours_de_repos)),
        (SELECT j.libelle
           FROM classe c JOIN jour_sans_cours j ON j.annee_scolaire_id = c.annee_scolaire_id
          WHERE c.id = classe AND jour_sans_cours_couvre(j, c.cycle_id, jour, demi)
          ORDER BY j.date_fin - j.date_debut, j.demi_journee IS NULL, j.cycle_id IS NULL,
                   j.date_debut, j.id
          LIMIT 1))
$$;
