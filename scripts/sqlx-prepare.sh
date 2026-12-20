#!/usr/bin/env bash
# Requêtes vérifiées à la compilation (D-016).
# Recrée la base `school_compile` avec le schéma complet (migrations commun/, ecole/ et cloud/,
# dans l'ordre de leurs horodatages), puis enregistre la description des requêtes dans `.sqlx/`.
#   ./scripts/sqlx-prepare.sh          → met `.sqlx/` à jour (à commiter)
#   ./scripts/sqlx-prepare.sh --check  → échoue si `.sqlx/` ne correspond plus au code
set -euo pipefail
cd "$(dirname "$0")/.."

DB_USER="${DB_USER:-school}"
DB_PASS="${DB_PASS:-school}"
BASE=school_compile
URL="postgres://${DB_USER}:${DB_PASS}@localhost:5432/${BASE}"
ADMIN="postgres://${DB_USER}:${DB_PASS}@localhost:5432/postgres"

./scripts/dev-db.sh >/dev/null
psql "$ADMIN" -qX -v ON_ERROR_STOP=1 -c "DROP DATABASE IF EXISTS ${BASE}" -c "CREATE DATABASE ${BASE}"
# Toutes les migrations, triées par nom de fichier (l'horodatage), en une transaction.
mapfile -t fichiers < <(find migrations -name '*.sql' -printf '%f\t%p\n' | sort | cut -f2)
psql "$URL" -qX -v ON_ERROR_STOP=1 -1 $(printf -- '-f %s ' "${fichiers[@]}") >/dev/null

DATABASE_URL="$URL" SQLX_OFFLINE=false cargo sqlx prepare --workspace "$@" -- --all-targets
