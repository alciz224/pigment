-- « Suivi des envois » (D-101 ; D130, D132, D136) : où en est chaque destinataire d'un message.
-- Une seule règle, lue par la liste, les cartes et le détail. Rien n'est stocké.
--
--   annule     le message a été annulé
--   lu         ouvert dans la boîte de réception, ou lu sur WhatsApp : la personne est informée
--   parti      un canal l'a emporté
--   attente    peut encore partir
--   boite      dans sa boîte de réception, et rien n'a été essayé dehors
--   refus      sans compte, et ne veut pas des messages automatiques
--   non_joint  tout ce qui a été essayé a échoué, ou il n'y avait aucun moyen de l'informer
--
-- `adresse_connue` : une adresse existe pour un canal demandé ; `joignable` : ce canal est aussi
-- allumé, et la personne ne l'a pas refusé (même règle que `Joignable::canaux`, essai
-- `le_suivi_et_le_moteur_disent_pareil`).
CREATE VIEW suivi_destinataire AS
SELECT d.id, d.ecole_id, d.annee_scolaire_id, d.message_id, d.tuteur_id, d.enseignant_id,
       d.utilisateur_id, p.compte, c.adresse_connue, c.joignable,
       CASE
           WHEN m.statut = 'annule' THEN 'annule'
           WHEN d.lu_le IS NOT NULL OR l.id IS NOT NULL OR v.statut = 'lu' THEN 'lu'
           WHEN v.statut IN ('envoye', 'delivre') THEN 'parti'
           WHEN m.statut = 'en_file' AND y.statut <> 'cloturee'
                AND (v.statut = 'en_attente'
                     OR c.reste AND NOT x.abandonne AND (m.perime_le IS NULL OR m.perime_le > now()))
               THEN 'attente'
           WHEN p.compte AND NOT x.essaye THEN 'boite'
           WHEN NOT p.compte AND m.origine = 'automatique' AND t.refuse_messages_automatiques
                AND cardinality(m.canaux_externes) > 0
               THEN 'refus'
           ELSE 'non_joint'
       END AS etat
  FROM destinataire_message d
  JOIN message m ON m.id = d.message_id
  JOIN annee_scolaire y ON y.id = d.annee_scolaire_id
  LEFT JOIN tuteur t ON t.id = d.tuteur_id
  LEFT JOIN enseignant n ON n.id = d.enseignant_id
  LEFT JOIN lecture_message l ON l.destinataire_message_id = d.id AND l.deleted_at IS NULL
  -- Un seul envoi vivant par destinataire (envoi_message_un_seul_vivant).
  LEFT JOIN envoi_message v ON v.destinataire_message_id = d.id AND v.deleted_at IS NULL
                           AND v.statut NOT IN ('echec', 'abandonne')
 CROSS JOIN LATERAL (SELECT d.utilisateur_id IS NOT NULL OR t.utilisateur_id IS NOT NULL
                            OR n.utilisateur_id IS NOT NULL AS compte) p
 CROSS JOIN LATERAL (
       SELECT count(*) > 0 AS essaye,
              coalesce(bool_or(a.statut = 'abandonne'), false) AS abandonne
         FROM envoi_message a
        WHERE a.destinataire_message_id = d.id AND a.deleted_at IS NULL) x
 CROSS JOIN LATERAL (
       SELECT coalesce(bool_or(k.adresse), false) AS adresse_connue,
              coalesce(bool_or(k.adresse AND k.permis), false) AS joignable,
              coalesce(bool_or(k.adresse AND k.permis AND NOT k.tombe), false) AS reste
         FROM (SELECT CASE q.canal
                          WHEN 'sms' THEN t.telephone IS NOT NULL
                          WHEN 'whatsapp' THEN t.consentement_whatsapp
                                               AND coalesce(t.whatsapp, t.telephone) IS NOT NULL
                          WHEN 'email' THEN t.email IS NOT NULL
                      END AND t.deleted_at IS NULL AS adresse,
                      NOT (m.origine = 'automatique' AND t.refuse_messages_automatiques)
                      AND EXISTS (SELECT 1 FROM configuration_canal g
                                   WHERE g.ecole_id = d.ecole_id AND g.canal = q.canal
                                     AND g.actif AND g.deleted_at IS NULL) AS permis,
                      EXISTS (SELECT 1 FROM envoi_message a
                               WHERE a.destinataire_message_id = d.id AND a.canal = q.canal
                                 AND a.deleted_at IS NULL) AS tombe
                 FROM unnest(m.canaux_externes) AS q (canal)
                WHERE t.id IS NOT NULL) k) c
 WHERE d.deleted_at IS NULL AND m.deleted_at IS NULL;
