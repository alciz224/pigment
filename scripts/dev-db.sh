#!/usr/bin/env bash
# Démarre PostgreSQL local et crée (si absents) le rôle et les bases du projet.
# Idempotent : peut être relancé à chaque début de session.
# Identifiants de DÉVELOPPEMENT uniquement, jamais en production.
set -euo pipefail

PG_VERSION="${PG_VERSION:-16}"
DB_USER="${DB_USER:-school}"
DB_PASS="${DB_PASS:-school}"

if command -v pg_ctlcluster >/dev/null 2>&1; then
  pg_ctlcluster "$PG_VERSION" main start 2>/dev/null || true
fi

for _ in $(seq 1 20); do
  pg_isready -h localhost -q && break
  sleep 0.5
done
pg_isready -h localhost

psql_admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }

if [ "$(psql_admin "SELECT 1 FROM pg_roles WHERE rolname='${DB_USER}'")" != "1" ]; then
  psql_admin "CREATE ROLE ${DB_USER} WITH LOGIN PASSWORD '${DB_PASS}' CREATEDB"
fi
# D-024 (4) : la réception d'une synchronisation recopie les lignes en mode « réplique »
# (déclencheurs et clés étrangères suspendus). PostgreSQL 16 réserve ce réglage au
# superutilisateur ; il se délègue une fois au rôle de l'application.
psql_admin "GRANT SET ON PARAMETER session_replication_role TO ${DB_USER}" >/dev/null
for db in school_dev school_test; do
  if [ "$(psql_admin "SELECT 1 FROM pg_database WHERE datname='${db}'")" != "1" ]; then
    psql_admin "CREATE DATABASE ${db} OWNER ${DB_USER}"
  fi
done

[ -f .env ] || { [ -f .env.example ] && cp .env.example .env; }
echo "PostgreSQL prêt : school_dev, school_test (rôle ${DB_USER})"
