# PROGRESS

## Phases
| # | Phase | Statut |
|---|-------|--------|
| 0 | Infrastructure de travail | Terminée |
| 1 | Analyse fonctionnelle | **Rédigée, à valider** |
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

## Fait (phase 1)
- `DOMAIN.md` : vision, acteurs, 12 modules + 2 transversaux, interactions, entités pivot,
  29 règles fondamentales (R1…R29, chacune reliée à sa décision d'origine), 11 risques,
  8 questions (Q1…Q8), feuille de route en tranches T0…T7, premiers processus P1…P9.
- `PROJECT.md` : vision et périmètre.

## Aucun code applicatif écrit à ce stade.

## Problèmes connus
- Le conteneur est éphémère : relancer `./scripts/dev-db.sh` à chaque session
  (et réinstaller sqlx-cli si le script de setup de l'environnement n'est pas en place).

## Décisions en attente
Voir `docs/DECISIONS.md` § En attente.
Mode de déploiement validé : D-004 (cloud + local par école + téléphones).

## Prochaine tâche
1. Validation par le porteur du projet de `DOMAIN.md`, en particulier les questions Q1…Q8
   (§ 8) et la feuille de route (§ 9).
2. Puis phase 2 pour la tranche T0 + T1 : modélisation détaillée des entités et du schéma
   PostgreSQL dans `DATA_MODEL.md`.
