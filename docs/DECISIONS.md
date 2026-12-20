# DECISIONS — Journal des décisions

Format : ID · date · statut (PROPOSÉE / VALIDÉE / REMPLACÉE) · décision · raison.

## D-001 · 2026-12-20 · VALIDÉE
Développement dans Claude Code (cloud) : Rust et PostgreSQL 16 disponibles
dans le conteneur, donc compilation et tests réels possibles depuis le téléphone.

## D-002 · 2026-12-20 · PROPOSÉE
Documentation réduite à 7 fichiers dans `docs/` (fusion REQUIREMENTS→DOMAIN,
DATABASE→DATA_MODEL, SERVICES+SELECTORS→ARCHITECTURE) + `CLAUDE.md`.
Raison : moins de duplication, documentation réellement maintenue.

## D-003 · 2026-12-20 · PROPOSÉE
Développement par tranches de modules plutôt qu'en cascade stricte sur les 10 modules.

## D-004 · 2026-12-20 · VALIDÉE
**Déploiement en trois niveaux :**
- **Cloud** : un serveur central commun à toutes les écoles.
- **Système local par école** : il pilote les opérations de l'école.
- **Téléphones** : saisie des données quotidiennes.

## D-005 · 2026-12-20 · PROPOSÉE — conséquences techniques de D-004
1. **Le même moteur Rust + PostgreSQL** tourne dans le cloud et dans chaque école
   (pas de SQLite) : un seul code, un seul schéma, une seule suite de tests.
2. **Identifiants UUID v7**, générés n'importe où (école, téléphone, cloud) sans collision,
   et triables dans le temps.
3. **Un seul écrivain par donnée** : les données opérationnelles d'une école sont écrites
   par son système local ; le cloud les reçoit (consolidation, sauvegarde, statistiques).
   Les référentiels communs (géographie, nomenclatures) sont écrits par le cloud et
   redescendent vers les écoles. Évite l'essentiel des conflits de synchronisation.
4. **Synchronisation par journal de changements (outbox)** : chaque écriture produit,
   dans la même transaction, une entrée de journal envoyée au cloud quand Internet
   est disponible. Pas de suppression physique (marqueur de suppression), colonne
   `version` pour le contrôle de concurrence.
5. **Téléphones** : clients de l'API Axum ; chaque saisie porte une clé d'idempotence
   pour qu'un envoi répété (réseau instable) ne crée pas de doublon.
6. **Connexion hors ligne** : les comptes d'une école sont disponibles localement
   pour qu'on puisse se connecter sans Internet.

Inconvénient : la synchronisation est un sous-système à part entière. Elle sera
conçue dès la modélisation (colonnes, journal), mais implémentée après le socle.

## En attente
- **Téléphones** : se connectent-ils au système local (Wi-Fi de l'école), au cloud, ou aux deux ?
  Doivent-ils fonctionner hors connexion ?
- **Écriture dans le cloud** : en dehors des référentiels, quelqu'un modifie-t-il des
  données directement dans le cloud (direction centrale, parents, ministère) ?
- **Saisie mobile** : quelles données (présences, notes, paiements…) et par qui
  (enseignants, surveillants, comptables, parents) ?
- **Opérateur du cloud** : réseau d'écoles d'un même promoteur, ou service ouvert à
  des écoles indépendantes ? (impacte l'isolation entre écoles)
- Technologie desktop du système local (Tauri envisagé).
- Règles guinéennes : cycles, notation (/10, /20), trimestres/semestres, compositions, examens.
- Comptes élèves : existent-ils ? Parents/tuteurs : comptes ou simples contacts ?
