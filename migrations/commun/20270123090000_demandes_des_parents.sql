-- B43 (D-102) : « Demandes des parents ». D78, D58 ; D-036.

-- L'absence dont parle une justification du portail, telle qu'elle est aujourd'hui : celle que
-- le parent a désignée ; si l'appel a été corrigé depuis (la ligne est retirée), une autre
-- absence du même jour, celle qui reste à justifier d'abord. Rien : il n'y a plus d'absence.
CREATE FUNCTION absence_visee(p_demande uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN o.deleted_at IS NULL THEN o.id ELSE (
               SELECT x.id
                 FROM inscriptions_de_la_chaine(d.inscription_id) AS c (inscription_id)
                 JOIN absence x ON x.inscription_id = c.inscription_id AND x.date = o.date
                               AND x.deleted_at IS NULL
                ORDER BY (x.statut = 'justifiee'), (x.demi_journee = o.demi_journee) DESC,
                         x.type, x.id
                LIMIT 1) END
      FROM demande_portail d
      JOIN absence o ON o.id = d.absence_id
     WHERE d.id = p_demande
$$;
