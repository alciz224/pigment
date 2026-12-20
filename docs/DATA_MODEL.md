# DATA_MODEL — Entités et schéma PostgreSQL

_(Phase 2 — non commencée.)_ Regroupe aussi DATABASE.md.

Pour chaque entité : responsabilité, attributs et types, obligatoires/facultatifs,
valeurs par défaut, relations et cardinalités, unicité, FK, CHECK, index,
règles ON DELETE / ON UPDATE.

## Conventions (proposées)
- Identifiants : UUID (à valider selon le mode de déploiement).
- Horodatages `timestamptz`, fuseau métier Africa/Conakry (UTC+0).
- Montants : `BIGINT` en GNF.
