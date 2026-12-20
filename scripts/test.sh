#!/usr/bin/env bash
# Lance toute la vérification : PostgreSQL prêt, formatage, clippy, tests.
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/dev-db.sh
set -a; . ./.env; set +a
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
