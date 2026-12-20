# PROGRESS

## Phases
| # | Phase | Statut |
|---|-------|--------|
| 0 | Infrastructure de travail | Terminée |
| 1 | Analyse fonctionnelle | À faire |
| 2 | Modélisation | À faire |
| 3 | Architecture technique | À faire |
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

## Aucun code applicatif écrit à ce stade.

## Problèmes connus
- Le conteneur est éphémère : relancer `./scripts/dev-db.sh` à chaque session
  (et réinstaller sqlx-cli si le script de setup de l'environnement n'est pas en place).

## Décisions en attente
Voir `docs/DECISIONS.md` § En attente (rôle des téléphones et écriture dans le cloud en priorité).
Mode de déploiement validé : D-004 (cloud + local par école + téléphones).

## Prochaine tâche
Phase 1 : analyse fonctionnelle (vision, acteurs, modules, interactions,
entités, règles, risques, décisions, feuille de route).
