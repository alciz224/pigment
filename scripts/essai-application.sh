#!/usr/bin/env bash
# Essai de bout en bout de l'application des enseignants (D-119) : une petite école, un vrai
# serveur d'école, puis l'application Flutter qui se relie, fait l'appel, perd le réseau, le
# retrouve, et se fait retirer par l'école. Ne touche à aucune base du projet.
#   scripts/essai-application.sh [binaire] [dossier-des-captures]
# PIGMENT_ANDROID=oui : sur le téléphone Android branché (`adb`, un téléphone simulé convient)
# au lieu de cette machine. Sans Flutter, l'essai est sauté avec un message.
set -euo pipefail
cd "$(dirname "$0")/.."
binaire="${1:-target/debug/serveur-ecole}"
captures="${2:-}"
if ! command -v flutter >/dev/null; then
  echo "ESSAI DE L'APPLICATION SAUTÉ : Flutter absent."
  exit 0
fi
[ -x "$binaire" ] || cargo build -q -p serveur-ecole
[ -z "$captures" ] || { mkdir -p "$captures"; captures=$(realpath "$captures"); }
base=pigment_essai_application
port=18095
racine=$(mktemp -d)
admin() {
  if [ "$(id -u)" = 0 ]; then su postgres -c "psql -q -v ON_ERROR_STOP=1 -tAc \"$1\""
  else sudo -u postgres psql -q -v ON_ERROR_STOP=1 -tAc "$1"; fi
}
nettoyer() {
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
trap 'statut=$?; [ $statut -ne 0 ] && { echo "--- journal du serveur"; tail -20 "$racine/serveur.log" 2>/dev/null || true; }; nettoyer; exit $statut' EXIT
admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
admin "CREATE DATABASE $base OWNER school" >/dev/null
export DATABASE_URL="postgres://school:school@localhost:5432/$base"

echo "--- petite école, et poste de la direction"
PIGMENT_BASE_ESSAI="$DATABASE_URL" cargo test -q -p coeur --test ecole_d_essai -- --ignored l_ecole_des_telephones \
  > "$racine/ecole.log" 2>&1 || { cat "$racine/ecole.log"; exit 1; }
cle=$(echo "rentree2026" | "$binaire" inscrire-poste 622000111 E01 "Poste de la direction" \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle" ] || { echo "ÉCHEC : pas de clé de poste"; exit 1; }

echo "--- serveur d'école"
ADRESSE_ECOUTE=0.0.0.0:$port "$binaire" > "$racine/serveur.log" 2>&1 &
pid=$!
for _ in $(seq 1 50); do
  curl -sf -m 5 --noproxy '*' -o /dev/null "http://127.0.0.1:$port/appareil/ecole" && break
  sleep 0.2
done

cd telephone
flutter pub get >/dev/null
if [ "${PIGMENT_ANDROID:-}" = oui ]; then
  echo "--- parcours sur le téléphone Android"
  # 10.0.2.2 : cette machine, vue d'un téléphone simulé.
  flutter test integration_test --no-pub -d "$(adb devices | sed -n 's/\tdevice$//p' | head -1)" --dart-define=PIGMENT_SERVEUR=10.0.2.2:$port --dart-define=PIGMENT_CLE="$cle"
else
  echo "--- parcours"
  PIGMENT_CAPTURES="$captures" flutter test essais/parcours_test.dart --no-pub \
    --dart-define=PIGMENT_SERVEUR=127.0.0.1:$port --dart-define=PIGMENT_CLE="$cle"
fi
