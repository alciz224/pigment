# CLAUDE.md — Règles de travail du projet

Projet : moteur métier de gestion scolaire (contexte guinéen), **sans interface
graphique** dans cette phase. Une application desktop viendra plus tard et
consommera le moteur ; elle ne contiendra aucune règle métier.

## Au début de chaque session
1. Lancer `./scripts/dev-db.sh` (démarre PostgreSQL, crée les bases si besoin). Dans le cloud,
   le hook `.claude/hooks/session-start.sh` le fait automatiquement.
2. Lire `docs/PROGRESS.md` (état, prochaine tâche) puis `docs/DECISIONS.md`.
3. Référence métier : le dépôt `alciz224/scolaire-guinee` (à attacher à la session),
   surtout `docs/modele-donnees.md` et ses décisions D01…D178. On y reprend les règles
   métier, pas la pile technique (D-007). Citer le numéro de la décision reprise.
4. Ne jamais contredire une décision validée sans le signaler explicitement.

## Stack (toute nouvelle dépendance doit être justifiée dans DECISIONS.md)
Rust stable, Cargo workspace, PostgreSQL 16, SQLx (+ sqlx-cli pour les
migrations ; requêtes vérifiées à la compilation, cache `.sqlx/`, D-016), Tokio, Serde, Tracing, Axum (API uniquement), thiserror.

## Architecture visée (à valider en phase 3)
- `domain` : entités, value objects, invariants, erreurs métier. Aucune dépendance à SQLx/Axum.
- `core` : services (écritures, transactions) et selectors (lectures), sur PostgreSQL.
- `sync` : synchronisation école ↔ cloud.
- Deux exécutables (D-008) : `serveur-ecole` (une école, hors ligne) et `serveur-cloud` (global).
- `api` : Axum, frontière HTTP mince.
- `bureau/` : l'application desktop (Tauri 2 + Svelte 5, D-059), écrans seulement, aucune règle
  métier ; elle suit `docs/ECRANS.md`.
- `portail/` : le portail web des familles (Svelte 5, D-111, D-114), servi par `serveur-cloud` ; écrans
  seulement (`docs/PORTAIL.md`). L'administration ne se refait pas sur le web.
- `telephone/` : l'application Android des enseignants (Flutter, D-035, D-119), servie par le serveur d'école ; elle montre le
  « carnet » que le moteur prépare, sans aucune règle (`docs/TELEPHONE.md`).
Pas d'abstraction (trait de repository, etc.) sans besoin réel.

## Règles non négociables
- Tout est organisé autour de **l'établissement** et de **l'année scolaire**.
- Élève (identité durable) ≠ Inscription (annuelle) ≠ compte utilisateur.
- Les invariants essentiels sont garantis par PostgreSQL (FK, UNIQUE, CHECK, EXCLUDE),
  pas seulement par Rust.
- Pas d'écrasement d'historique : transferts, changements de classe, corrections = opérations tracées.
- Montants en GNF stockés en entiers (`BIGINT`), jamais en flottants.
- Toute opération multi-tables est atomique (transaction).

## Skills du projet (`.claude/skills/`)
- `/tranche-service` : implémenter des services de bout en bout (spécification → code → tests → contre-épreuve).
- `/nouvelle-table` : toute migration (conventions, contraintes nommées et traduites, portée).
- `/reference` : consulter scolaire-guinee (métier seulement, décisions citées, hypothèses marquées).
- `/fin-etape` : vérifications, documents, commit, push, compte rendu.
- `/design-ecran` : tout écran ou formulaire du bureau (données → composants, charte D-104, captures).
- `/design-ux-ui-match` : comparer un écran (bureau ou portail) à son modèle et aux écrans validés ; corriger les écarts non voulus.
- `/registre-erreurs` : inscrire chaque erreur corrigée dans `docs/ERREURS.md` ; relire ses « Règles tirées » avant de coder.
- `/regles-prealables` : avant tout écran ou service, retrouver les décisions déjà validées qui le
  touchent (et le mémo des oublis) ; jamais de contradiction silencieuse.

## Exploitation : deux systèmes
Le serveur d'école s'installe sous **Windows** (`scripts/windows/`) et sous **Linux**
(`scripts/*.sh`) ; le cloud sous Linux (D-053). Tout changement d'exploitation se fait pour les
deux, avec ses deux essais dans `scripts/test.sh`. Ne jamais retirer l'un des deux.

## Méthode
- Travail par phases (voir `docs/PROGRESS.md`) et par tranches de modules.
- Ne pas inventer de règle métier sans la marquer **[HYPOTHÈSE]**.
- Présenter avantages/inconvénients quand plusieurs options existent, puis recommander.
- Toujours dire si le code a été **compilé et testé** ou seulement rédigé.
- Rien n'est terminé sans tests exécutés (`cargo test`, tests d'intégration PostgreSQL).
- Mettre à jour les documents de `docs/` après chaque étape importante.
- Avancer de façon autonome ; ne poser une question que pour une décision métier essentielle.
