#!/usr/bin/env bash
# Restaure une sauvegarde de Pigment dans une base NEUVE, puis la vérifie (D-053).
#
#   set -a; . /etc/pigment/ecole.env; set +a
#   ADMIN_URL=postgres://...@localhost/postgres ./scripts/restaurer.sh <fichier.dump> <base neuve>
#
# La base en service n'est jamais touchée : on restaure à côté, on vérifie, puis on bascule
# (changer le nom de la base dans /etc/pigment/<serveur>.env et redémarrer le service).
# Vérifications : la restauration passe sans erreur, les migrations y sont toutes, et chaque
# table est comptée (le total est affiché, à comparer avec la base d'origine).
set -euo pipefail

fichier="${1:?fichier .dump}"
neuve="${2:?nom de la base neuve}"
[ -n "${ADMIN_URL:-}" ] || { echo "ADMIN_URL absente : adresse de la base postgres, en administrateur." >&2; exit 2; }
[ -f "$fichier" ] || { echo "Introuvable : $fichier" >&2; exit 2; }
case "$neuve" in *[!a-z0-9_]*|'') echo "Nom de base : lettres minuscules, chiffres, _" >&2; exit 2 ;; esac

existe=$(psql "$ADMIN_URL" -tAc "SELECT 1 FROM pg_database WHERE datname = '$neuve'")
[ "$existe" != 1 ] || { echo "La base $neuve existe déjà : choisir un autre nom." >&2; exit 1; }
# La base appartient au rôle de l'application (PIGMENT_ROLE, défaut pigment), et la
# restauration se fait sous son nom (DATABASE_URL, celle de /etc/pigment/<serveur>.env) :
# les tables sont à lui, comme avant.
role="${PIGMENT_ROLE:-pigment}"
psql "$ADMIN_URL" -qc "CREATE DATABASE $neuve OWNER $role ENCODING 'UTF8' TEMPLATE template0"
cible="${DATABASE_URL:-$ADMIN_URL}"
cible="${cible%/*}/$neuve"

pg_restore --no-owner --exit-on-error --dbname="$cible" "$fichier"

migrations=$(psql "$cible" -tAc "SELECT count(*) FROM _sqlx_migrations WHERE success")
read -r -d '' compte <<'SQL' || true
SELECT coalesce(sum((xpath('/row/n/text()',
       query_to_xml(format('SELECT count(*) AS n FROM %I.%I', schemaname, relname),
                    false, true, '')))[1]::text::bigint), 0)
  FROM pg_stat_user_tables
SQL
lignes=$(psql "$cible" -tAc "$compte")
echo "Restaurée : $neuve — $migrations migrations, $lignes lignes."
echo "Pour basculer : mettre /$neuve à la fin de DATABASE_URL dans /etc/pigment/<serveur>.env, puis"
echo "  systemctl restart pigment-<serveur>"
