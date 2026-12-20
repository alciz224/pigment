# TESTING — Stratégie de tests

## Environnement
- PostgreSQL 16 local, lancé par `./scripts/dev-db.sh`.
- Rôle `school` avec `CREATEDB` : `#[sqlx::test]` crée une base isolée par test
  et y applique les migrations.
- Bases : `school_dev` (développement), `school_test`.

## Types de tests prévus
Unitaires (domaine), services, selectors, contraintes SQL, transactions,
concurrence (opérations simultanées de plusieurs administrateurs), cas limites.

## Commandes
`cargo test` · `cargo clippy --all-targets -- -D warnings` · `cargo fmt --check`
