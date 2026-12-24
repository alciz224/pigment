# Bilan du moteur — fin de la phase 8 (2026-12-24)

Moteur de gestion scolaire pour la Guinée, sans interface. Rust + PostgreSQL 16. Règles métier
reprises de `alciz224/scolaire-guinee` (décisions D… citées partout), décisions propres au
projet D-001 à D-054 (`docs/DECISIONS.md`).

## Ce que le moteur fait

| Domaine | Contenu |
|---|---|
| Établissement, année | écoles, cycles, niveaux, classes, salles, calendrier, périodes, ouverture et clôture d'année |
| Accès | comptes, rôles, permissions recalculées à chaque opération, appareils, sessions, traces |
| Scolarité | élèves (identité durable), inscriptions annuelles, changements de classe, doublons et fusions, import CSV, réinscription, transferts entre écoles (exeat, dossier, réception par code) |
| Évaluation | programme, coefficients, évaluations, notes, moyennes, clôture de période, bulletins, conseils, décisions de fin d'année, examens blancs, résultats des examens nationaux (reçus de dehors) |
| Assiduité | appels, retards, absences, justifications, dispenses, jours sans cours, compteurs et seuils |
| Finances (GNF, entiers) | types de frais, tarifs, échéanciers, frais des élèves, réductions, paiements, reçus, annulations, arrêté de caisse, impayés, dérogations, blocages, arriérés |
| Discipline | incidents, sanctions, conseil de discipline, recours, conduite au bulletin |
| Emploi du temps | horaires, versions, séances, conflits, indisponibilités, modifications au jour le jour, remplaçants, génération de la semaine type |
| Messages | canaux, modèles, messages manuels et automatiques, boîtes de réception, envoi externe par le cloud |
| Portails parents et élèves (cloud) | comptes, rattachement, notes, bulletins, assiduité, finances, discipline, emploi du temps, demandes |
| Synchronisation | école ↔ cloud par lots versionnés, conflits tracés, fichier USB, restauration d'une école depuis le cloud |
| Exploitation | serveur d'école sous **Windows et Linux**, cloud sous Linux, installation, sauvegardes, restauration |

Chiffres : environ 82 000 lignes de Rust, 51 migrations, environ 300 services et lectures, 260
routes du bureau et 20 du portail, 439 tests sur PostgreSQL et deux essais d'exploitation.

## Ce qui le rend sûr
- Les invariants sont tenus par PostgreSQL : clés composites par école, unicités partielles,
  CHECK, EXCLUDE, déclencheurs. Rust contrôle aussi, mais la base a le dernier mot.
- Toute écriture se fait dans une transaction ; les droits y sont recalculés ; verrous explicites
  et verrou optimiste (version) sur les fiches.
- Pas d'effacement : suppressions logiques, corrections tracées, historique gardé.
- Chaque protection importante a sa contre-épreuve : on la retire, le test doit échouer
  (`docs/TESTING.md`).
- Refus HTTP en français, codes stables ; `ecole_id` jamais exposé côté école.
- Relecture de sécurité (F3) : une faille de synchronisation trouvée et corrigée (D-054).

## Tenue à la charge (F3)
Une école simulée de 3 000 élèves et 60 classes, avec un trimestre complet : toutes les lectures
d'écran répondent en 4 à 35 ms, les impayés en 0,45 s, la clôture du trimestre (3 000 bulletins)
en 5,8 s, la première synchronisation en moins d'une seconde. Mesures dans `docs/TESTING.md`,
à refaire avec `scripts/mesurer.sh`.

## Limites connues
- Pas encore essayé sur un vrai PC Windows : tâches planifiées, pare-feu, veille.
- Les mesures viennent d'un conteneur de développement, pas d'un PC d'école.
- Les hypothèses de métier sont marquées **[HYPOTHÈSE]** dans `docs/DECISIONS.md` et
  `docs/SERVICES.md` : à confirmer avec des écoles.
- L'envoi externe (SMS, WhatsApp) passe par un fournisseur à choisir.

## La suite : phase 9
Préparer l'interface : décrire les écrans et ce que chacun lit et écrit, à partir des routes
existantes. L'application desktop, puis les applications mobiles, consommeront le moteur sans
porter de règle métier.
