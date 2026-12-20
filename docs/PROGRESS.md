# PROGRESS

## Phases
| # | Phase | Statut |
|---|-------|--------|
| 0 | Infrastructure de travail | Terminée |
| 1 | Analyse fonctionnelle | **Validée** (2026-12-20) |
| 2 | Modélisation | **T0 + T1 validée** (2026-12-20) |
| 3 | Architecture technique | **Rédigée, à valider** |
| 4 | Infrastructure code (workspace, SQLx, migrations) | À faire |
| 5 | Domaine | À faire |
| 6 | Services et selectors | À faire |
| 7 | Tests et validation | Continu |
| 8 | Finalisation du moteur | À faire |
| 9 | Préparation de l'interface | À faire |

## Fait (phase 0)
- Ancien projet pigment retiré (reste sur `main` et dans l'historique).
- PostgreSQL 16 local, rôle `school` (CREATEDB), bases `school_dev` et `school_test`.
- Extensions disponibles : btree_gist, citext, pg_trgm, pgcrypto, unaccent.
- sqlx-cli installé (postgres, rustls).
- `scripts/dev-db.sh`, `.env.example`, `rust-toolchain.toml`, `CLAUDE.md`, squelette `docs/`.

## Fait (phase 1)
- `DOMAIN.md` : vision, acteurs, 12 modules + 2 transversaux, interactions, entités pivot,
  29 règles fondamentales (R1…R29, chacune reliée à sa décision d'origine), 11 risques,
  8 questions (Q1…Q8), feuille de route en tranches T0…T7, premiers processus P1…P9.
- `PROJECT.md` : vision et périmètre.

## Fait (phase 2, T0 + T1)
- `DATA_MODEL.md` : conventions, 40 tables spécifiées (colonnes, types, unicités, clés
  composites, CHECK, contrainte d'exclusion, index), 7 points chauds de concurrence,
  nouveau risque K12 (séquence de synchronisation), 6 points à valider.

## Fait (phase 3)
- `ARCHITECTURE.md` : crates, contexte d'exécution, forme des services, transactions et
  verrous, 14 groupes de services T0 + T1, lectures, erreurs, parade K12, serveurs,
  dépendances justifiées, 4 points à valider.

## Aucun code applicatif écrit à ce stade.

## Problèmes connus
- Le conteneur est éphémère : relancer `./scripts/dev-db.sh` à chaque session
  (et réinstaller sqlx-cli si le script de setup de l'environnement n'est pas en place).

## Décisions en attente
Voir `docs/DECISIONS.md` § En attente.
Mode de déploiement validé : D-004 (cloud + local par école + téléphones).

## Prochaine tâche
1. Validation des 4 points de `ARCHITECTURE.md` § 9.
2. Puis phase 4 : infrastructure de code (workspace, migrations T0, erreurs, tests de base).
   **Premier code du projet.**
