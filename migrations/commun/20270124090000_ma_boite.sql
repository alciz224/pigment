-- Ma boîte (D-103 ; D132, D-038) : ce qu'un membre du personnel a reçu, une seule règle pour
-- l'écran, « Aujourd'hui » et la lecture. On part de son compte et de sa fiche d'enseignant
-- (un index chacun), jamais de tous les destinataires de l'école. Adressé au compte et à la
-- fiche reliée ensuite, un message n'y est qu'une fois. D'une année clôturée, il se lit
-- encore, mais n'est plus « à lire » : la base n'y écrit plus rien.
CREATE FUNCTION messages_recus(p_ecole uuid, p_utilisateur uuid)
RETURNS TABLE (message_id uuid, destinataires uuid[], a_lire boolean)
LANGUAGE sql STABLE ROWS 100 AS $$
    SELECT m.id, array_agg(d.id ORDER BY d.id),
           NOT bool_or(d.lu_le IS NOT NULL) AND y.statut <> 'cloturee'
      FROM (SELECT x.id, x.message_id, x.lu_le
              FROM destinataire_message x
             WHERE x.utilisateur_id = p_utilisateur AND x.ecole_id = p_ecole
               AND x.deleted_at IS NULL
            UNION ALL
            SELECT x.id, x.message_id, x.lu_le
              FROM enseignant e
              JOIN destinataire_message x ON x.enseignant_id = e.id AND x.ecole_id = p_ecole
             WHERE e.utilisateur_id = p_utilisateur AND e.ecole_id = p_ecole
               AND x.deleted_at IS NULL) d
      JOIN message m ON m.id = d.message_id
      JOIN annee_scolaire y ON y.id = m.annee_scolaire_id
     WHERE m.deleted_at IS NULL AND m.statut <> 'annule'
     GROUP BY m.id, y.statut
$$;
