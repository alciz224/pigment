#!/usr/bin/env bash
# Essai des scripts Windows (D-054) sur la machine de développement, avec PowerShell 7 :
# installation dans un dossier vide (-SansWindows : sans tâches planifiées, pare-feu ni veille,
# propres à Windows), serveur lancé avec `--config` et son journal dans un fichier,
# sauvegarde et rotation, restauration comptée table par table. Les commandes propres à
# Windows (tâches, icacls, pare-feu, powercfg) ne s'essaient que sur un vrai Windows.
set -euo pipefail
cd "$(dirname "$0")/../.."
# Sans PowerShell, l'essai échoue : les deux systèmes sont maintenus (D-053). Pour le sauter
# exprès sur une machine sans PowerShell : PIGMENT_SANS_ESSAI_WINDOWS=1.
if ! command -v pwsh >/dev/null; then
  [ "${PIGMENT_SANS_ESSAI_WINDOWS:-}" = 1 ] && { echo "essai Windows sauté (demandé)."; exit 0; }
  echo "ÉCHEC : PowerShell (pwsh) absent ; l'installer (.claude/hooks/session-start.sh le fait)."
  exit 1
fi
binaire="${1:-target/debug/serveur-ecole}"
racine=$(mktemp -d)
base=pigment_essai_win
restauree=pigment_essai_win2
admin_url=postgres://pigment_admin_essai:essai@localhost:5432/postgres
pgbin=$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -1)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
nettoyer() {
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $restauree" >/dev/null 2>&1 || true
  admin "DROP DATABASE IF EXISTS $base" >/dev/null 2>&1 || true
  admin "DROP ROLE IF EXISTS pigment_admin_essai" >/dev/null 2>&1 || true
  rm -rf "$racine"
}
trap nettoyer EXIT
nettoyer; racine=$(mktemp -d)
admin "CREATE ROLE pigment_admin_essai SUPERUSER LOGIN PASSWORD 'essai'" >/dev/null
# POSIXLY_CORRECT : les outils de PostgreSQL 16 lisent leurs options comme sous Windows, où une
# option écrite après l'adresse est ignorée (E-274).
ps() { POSIXLY_CORRECT=1 pwsh -NoProfile -NonInteractive -File "$@"; }

echo "--- installation (PowerShell)"
ps scripts/windows/installer.ps1 -Binaire "$binaire" -PgBin "$pgbin" -AdminUrl "$admin_url" \
  -Base $base -Ecoute 127.0.0.1:18081 -Racine "$racine" -SansWindows
config="$racine/ProgramData/Pigment/ecole.env"
for f in "$config" "$racine/Program Files/Pigment/serveur-ecole" "$racine/Program Files/Pigment/sauvegarder.ps1" "$racine/Program Files/Pigment/lancer.ps1"; do
  [ -e "$f" ] || { echo "ÉCHEC : $f manque"; exit 1; }
done
avant=$(sha256sum "$config")
ps scripts/windows/installer.ps1 -Binaire "$binaire" -PgBin "$pgbin" -AdminUrl "$admin_url" \
  -Base $base -Racine "$racine" -SansWindows >/dev/null
[ "$(sha256sum "$config")" = "$avant" ] || { echo "ÉCHEC : configuration réécrite"; exit 1; }

echo "--- l'application des enseignants, posée puis remplacée (D-120)"
kit="$racine/clé USB"; mkdir "$kit"
poser() { ps scripts/windows/installer.ps1 -Binaire "$binaire" -PgBin "$pgbin" -AdminUrl "$admin_url" -Base $base -Racine "$racine" -SansWindows -DossierTelephone "$kit" >/dev/null; }
printf 'essai' > "$kit/pigment-telephone-essai-11.apk"; poser
if grep -q TELEPHONE_DOSSIER "$config"; then echo "ÉCHEC : une application d'essai est acceptée"; exit 1; fi
printf 'la neuvième' > "$kit/pigment-telephone-9.apk"; poser
printf 'la dixième !' > "$kit/pigment-telephone-10.apk"; poser
[ "$(ls "$racine/Program Files/Pigment/telephone")" = pigment-telephone-10.apk ] || { echo "ÉCHEC : l'ancienne application reste"; exit 1; }
[ "$(grep -c '^TELEPHONE_DOSSIER=' "$config")" = 1 ] || { echo "ÉCHEC : dossier de l'application mal écrit"; exit 1; }
[ "$(grep -v '^TELEPHONE_DOSSIER=' "$config" | sha256sum | cut -d' ' -f1)" = "${avant%% *}" ] || { echo "ÉCHEC : configuration réécrite"; exit 1; }
rm "$kit"/*.apk; poser; [ -f "$racine/Program Files/Pigment/telephone/pigment-telephone-10.apk" ] || { echo "ÉCHEC : application perdue"; exit 1; }

echo "--- serveur lancé avec --config, journal dans un fichier"
env -u DATABASE_URL -u RUST_LOG "$racine/Program Files/Pigment/serveur-ecole" --config "$config" &
pid=$!
for _ in $(seq 1 60); do curl -sf http://127.0.0.1:18081/sante >/dev/null && break; sleep 0.5; done
curl -sf http://127.0.0.1:18081/sante | grep -q ok || { echo "ÉCHEC : pas de réponse"; exit 1; }
[ "$(curl -sf -m 10 http://127.0.0.1:18081/telephone/pigment.apk)" = "la dixième !" ] || { echo "ÉCHEC : le serveur ne donne pas l'application"; exit 1; }
kill "$pid"; wait "$pid" 2>/dev/null || true; pid=
grep -q "serveur démarré" "$racine/ProgramData/Pigment/journaux/ecole.log" || { echo "ÉCHEC : journal vide"; exit 1; }

echo "--- sauvegarde (PowerShell)"
ps scripts/windows/sauvegarder.ps1 -Config "$config"
sleep 1; ps scripts/windows/sauvegarder.ps1 -Config "$config" -Garder 2 >/dev/null
sleep 1; ps scripts/windows/sauvegarder.ps1 -Config "$config" -Garder 2 >/dev/null
[ "$(ls "$racine/ProgramData/Pigment/sauvegardes" | wc -l)" = 2 ] || { echo "ÉCHEC : rotation"; exit 1; }
dump=$(ls -1t "$racine"/ProgramData/Pigment/sauvegardes/*.dump | head -1)

echo "--- restauration (PowerShell)"
ps scripts/windows/restaurer.ps1 -Config "$config" -Fichier "$dump" -Base $restauree -AdminUrl "$admin_url"
url=$(grep '^DATABASE_URL=' "$config" | cut -d= -f2-)
read -r -d '' requete <<'SQL' || true
SELECT string_agg(relname || '=' || (xpath('/row/n/text()',
       query_to_xml(format('SELECT count(*) AS n FROM %I', relname), false, true, '')))[1]::text,
       ',' ORDER BY relname)
  FROM pg_stat_user_tables
SQL
[ "$(psql "$url" -tAc "$requete")" = "$(psql "${url%/*}/$restauree" -tAc "$requete")" ] || { echo "ÉCHEC : tables différentes"; exit 1; }
echo "--- synchronisation automatique (D-096)"
# Relié à un cloud absent : le serveur essaie de lui-même et le note, avec la configuration écrite par l'installateur.
psql "$url" -qAtc "INSERT INTO liaison_cloud (id, adresse, cle) VALUES (1, 'http://127.0.0.1:9', repeat('a', 64))"
env -u DATABASE_URL -u RUST_LOG "$racine/Program Files/Pigment/serveur-ecole" --config "$config" &
pid=$!
for _ in $(seq 1 60); do
  passes=$(psql "$url" -qAtc "SELECT count(*) FROM passe_synchro"); [ "$passes" = 1 ] && break; sleep 0.25
done
[ "$passes" = 1 ] || { echo "ÉCHEC : la synchronisation ne part pas toute seule"; exit 1; }
kill "$pid"; wait "$pid" 2>/dev/null || true; pid=
echo "--- un arrêt avant le journal laisse sa raison"
mkdir -p "$racine/lance/journaux"
(POSIXLY_CORRECT=1 timeout 6 pwsh -NoProfile -NonInteractive -File scripts/windows/lancer.ps1 -Binaire "$binaire" -Config "$racine/lance/absente.env" || true)
grep -q "arrêté (code 2)" "$racine/lance/journaux/dernier-arret.log" && grep -q "absente.env" "$racine/lance/journaux/dernier-arret.log" \
  || { cat "$racine/lance/journaux/dernier-arret.log"; echo "ÉCHEC : raison de l'arrêt perdue"; exit 1; }

echo "ESSAI WINDOWS RÉUSSI (hors tâches planifiées, pare-feu et veille)"
