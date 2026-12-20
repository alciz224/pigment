#!/usr/bin/env bash
# Lance toute la vérification : PostgreSQL prêt, formatage, clippy, cache SQLx, tests.
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/dev-db.sh
set -a; . ./.env; set +a
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
# Le cache .sqlx/ doit correspondre aux requêtes et aux migrations (D-016).
./scripts/sqlx-prepare.sh --check
cargo test
