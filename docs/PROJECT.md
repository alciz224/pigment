# PROJECT — Vision

Moteur de gestion scolaire pour plusieurs écoles guinéennes (publiques ou privées,
enseignement général ou franco-arabe), qui fonctionne **sans Internet** dans chaque école
et se synchronise avec un cloud commun.

- **serveur-cloud** : un seul, global. Référentiels nationaux, consolidation, sauvegarde,
  portails familles, envois de messages.
- **serveur-ecole** : un par école, sur un PC. Pilote toutes les opérations de l'école.
- **Appareils** : téléphones des enseignants (appel, notes, appréciations).

Phase actuelle : moteur métier en Rust + PostgreSQL, **sans interface graphique**.

## Périmètre
Modules M1 à M12 et transversaux T1, T2 : voir `DOMAIN.md` § 3.

## Hors périmètre v1 (repris de la référence, D161)
Hiérarchie éducative (IRE, DPE, DCE) ; justificatif scanné ; avances et remboursements ;
dépenses de l'école ; vérification automatique du mobile money ; paiement en ligne ;
anonymat des copies ; import des résultats nationaux ; messagerie interne ; école sans ordinateur.
Interfaces graphiques (bureau, mobile, portails web) : phase 9 et au-delà.

## Référence métier
`alciz224/scolaire-guinee`, `docs/modele-donnees.md` (D-007).
