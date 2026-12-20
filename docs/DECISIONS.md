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

## En attente
- **Mode de déploiement** : serveur central en ligne, ou base locale par école
  (hors connexion) avec synchronisation ? Impacte PostgreSQL/SQLite côté desktop,
  identifiants (UUID), multi-établissements, synchronisation.
- Technologie desktop (Tauri envisagé : appel direct du moteur Rust).
- Règles guinéennes : cycles, notation (/10, /20), trimestres/semestres, compositions, examens.
- Comptes élèves : existent-ils ? Parents/tuteurs : comptes ou simples contacts ?
