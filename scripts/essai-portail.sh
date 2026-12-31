#!/usr/bin/env bash
# Essai de bout en bout du portail web des familles (D-114) : une petite école reliée à un vrai
# cloud, le portail construit et servi par ce cloud, puis le parcours dans un vrai navigateur, à
# la taille d'un téléphone (le papier de l'école, un compte créé soi-même, le code montré à
# l'école, mot de passe oublié, poste partagé). Le cloud est installé dans un dossier vide par
# `installer.sh`, comme pour de vrai. Ne touche à aucune base du projet.
#   scripts/essai-portail.sh [dossier-des-captures]
# Sans Node.js, l'essai est sauté avec un message (le moteur reste testé).
set -euo pipefail
cd "$(dirname "$0")/.."
captures="${1:-}"
if ! command -v node >/dev/null || ! command -v npm >/dev/null; then
  echo "ESSAI DU PORTAIL SAUTÉ : Node.js absent."
  exit 0
fi
cargo build -q -p serveur-cloud
cloud=target/debug/serveur-cloud
base=pigment_essai_portail
base_cloud=pigment_essai_portail_cloud
port_cloud=18093
racine=$(mktemp -d)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
nettoyer() {
  [ -n "${pid_cloud:-}" ] && kill "$pid_cloud" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  admin "DROP DATABASE IF EXISTS $base_cloud WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
trap 'statut=$?; [ $statut -ne 0 ] && { echo "--- journal du cloud"; tail -20 "$racine/cloud.log" 2>/dev/null || true; }; nettoyer; exit $statut' EXIT
for b in "$base" "$base_cloud"; do admin "DROP DATABASE IF EXISTS $b WITH (FORCE)" >/dev/null; done
admin "CREATE DATABASE $base OWNER school" >/dev/null
export PIGMENT_BASE_ESSAI="postgres://school:school@localhost:5432/$base"

echo "--- portail construit"
(
  cd portail
  [ -d node_modules ] || npm ci --no-audit --no-fund >/dev/null
  npm run --silent verifier >/dev/null
  npm run --silent build >/dev/null
)

echo "--- cloud installé, qui sert le portail"
installer() {
  PIGMENT_RACINE="$racine/machine" PIGMENT_SANS_SYSTEMD=1 PIGMENT_BASE=$base_cloud \
    PIGMENT_SAUVEGARDES=/sauvegardes ADRESSE_ECOUTE=127.0.0.1:$port_cloud ./scripts/installer.sh "$@"
}
mkdir "$racine/vide"
if installer cloud "$cloud" "$racine/vide" 2>/dev/null; then echo "ÉCHEC : un portail vide est installé"; exit 1; fi
if installer ecole "$cloud" portail/dist 2>/dev/null; then echo "ÉCHEC : le portail s'installe à l'école"; exit 1; fi
# D'abord sans le portail, puis avec : une machine déjà en service le reçoit, sa configuration gardée.
installer cloud "$cloud" >/dev/null
configuration="$racine/machine/etc/pigment/cloud.env"
avant=$(cat "$configuration")
for _ in 1 2; do installer cloud "$cloud" portail/dist >/dev/null; done
[ "$(cat "$configuration")" = "$avant
PORTAIL_DOSSIER=/usr/local/share/pigment/portail" ] || { echo "ÉCHEC : configuration du cloud"; exit 1; }
diff -r portail/dist "$racine/machine/usr/local/share/pigment/portail" || { echo "ÉCHEC : portail mal copié"; exit 1; }
set -a; . "$configuration"; set +a
export PORTAIL_DOSSIER="$racine/machine$PORTAIL_DOSSIER"
cloud="$racine/machine/usr/local/bin/serveur-cloud"
# Un dossier annoncé et vide : le cloud refuse de démarrer, en français.
if PORTAIL_DOSSIER="$racine/vide" timeout 60 "$cloud" > "$racine/refus.log" 2>&1; then
  echo "ÉCHEC : un portail vide est accepté"; exit 1
fi
grep -q "pas de page d'entrée" "$racine/refus.log" || { cat "$racine/refus.log"; exit 1; }
cle_cloud=$("$cloud" declarer-ecole "Groupe scolaire Kaloum" 2>/dev/null \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle_cloud" ] || { echo "ÉCHEC : pas de clé du cloud"; exit 1; }
# Les codes des SMS s'écrivent dans le journal : seulement ici, pour les lire à la place du téléphone.
PORTAIL_CODES_JOURNAL=1 "$cloud" > "$racine/cloud.log" 2>&1 &
pid_cloud=$!
for _ in $(seq 1 50); do
  curl -sf -o /dev/null "http://127.0.0.1:$port_cloud/sante" && break
  sleep 0.2
done

echo "--- petite école, ses familles, première synchronisation"
export PIGMENT_CLOUD="http://127.0.0.1:$port_cloud" PIGMENT_CLOUD_CLE="$cle_cloud"
cargo test -q -p synchro --test famille_d_essai -- --ignored --nocapture les_familles \
  > "$racine/ecole.log" 2>&1 || { cat "$racine/ecole.log"; exit 1; }
papier=$(sed -n 's/.*papier: //p' "$racine/ecole.log")
[ -n "$papier" ] || { echo "ÉCHEC : pas de papier"; cat "$racine/ecole.log"; exit 1; }

echo "--- parcours"
cd portail
PIGMENT_URL="$PIGMENT_CLOUD" PIGMENT_PAPIER="$papier" PIGMENT_JOURNAL="$racine/cloud.log" \
  PIGMENT_BASE_CLOUD="$DATABASE_URL" PIGMENT_CLOUD_PID="$pid_cloud" PIGMENT_CAPTURES="$captures" \
  node essais/parcours.mjs
