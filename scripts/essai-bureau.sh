#!/usr/bin/env bash
# Essai de bout en bout de l'application du bureau (D-059, D-060) : une petite école (une
# classe, trois élèves, poste inscrit), un vrai serveur d'école, l'interface construite, puis le parcours dans un
# vrai navigateur (relier le poste, refus en français, connexion, « Aujourd'hui », menu,
# déconnexion ; « Faire l'appel » : une absente, un retard, puis la feuille relue). Ne touche à aucune base du projet.
#   scripts/essai-bureau.sh [binaire] [dossier-des-captures]
# Sans Node.js, l'essai est sauté avec un message (le moteur reste testé).
set -euo pipefail
cd "$(dirname "$0")/.."
binaire="${1:-target/debug/serveur-ecole}"
captures="${2:-}"
if ! command -v node >/dev/null || ! command -v npm >/dev/null; then
  echo "ESSAI DU BUREAU SAUTÉ : Node.js absent."
  exit 0
fi
[ -x "$binaire" ] || cargo build -q -p serveur-ecole
# D-096 : un vrai cloud, pour relier l'école et échanger depuis l'écran.
cargo build -q -p serveur-cloud
cloud=target/debug/serveur-cloud
base=pigment_essai_bureau
base_cloud=pigment_essai_bureau_cloud
port_serveur=18090
port_cloud=18092
port_interface=14173
racine=$(mktemp -d)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
nettoyer() {
  [ -n "${pid_serveur:-}" ] && kill "$pid_serveur" 2>/dev/null || true
  [ -n "${pid_interface:-}" ] && kill "$pid_interface" 2>/dev/null || true
  [ -n "${pid_cloud:-}" ] && kill "$pid_cloud" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  admin "DROP DATABASE IF EXISTS $base_cloud WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
echec() { echo "--- journal du cloud"; tail -20 "$racine/cloud.log" 2>/dev/null || true
         echo "--- journal du serveur"; tail -20 "$racine/serveur.log" 2>/dev/null || true
         echo "--- journal de l'interface"; tail -20 "$racine/interface.log" 2>/dev/null || true; }
trap 'statut=$?; [ $statut -ne 0 ] && echec; nettoyer; exit $statut' EXIT
admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
admin "CREATE DATABASE $base OWNER school" >/dev/null
admin "DROP DATABASE IF EXISTS $base_cloud WITH (FORCE)" >/dev/null
admin "CREATE DATABASE $base_cloud OWNER school" >/dev/null
export DATABASE_URL="postgres://school:school@localhost:5432/$base"

echo "--- petite école (CM2 A, trois élèves) et poste inscrit"
# La même petite école que les tests du moteur (commun::notes::preparer), écrite dans la base.
PIGMENT_BASE_ESSAI="$DATABASE_URL" cargo test -q -p coeur --test ecole_d_essai -- --ignored la_petite_ecole \
  > "$racine/ecole.log" 2>&1 || { cat "$racine/ecole.log"; exit 1; }
cle=$(echo "rentree2026" | "$binaire" inscrire-poste 622000111 E01 "Poste de l'essai" \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle" ] || { echo "ÉCHEC : pas de clé de poste"; exit 1; }

echo "--- cloud"
url_cloud="postgres://school:school@localhost:5432/$base_cloud"
cle_cloud=$(DATABASE_URL="$url_cloud" "$cloud" declarer-ecole "Groupe scolaire Kaloum" 2>/dev/null \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle_cloud" ] || { echo "ÉCHEC : pas de clé du cloud"; exit 1; }
DATABASE_URL="$url_cloud" ADRESSE_ECOUTE=127.0.0.1:$port_cloud "$cloud" > "$racine/cloud.log" 2>&1 &
pid_cloud=$!

echo "--- serveur d'école et interface"
# Ouvert au réseau : l'écran « Postes et téléphones » donne une vraie adresse (D-097), et
# l'application à installer (D-120) ; son contenu ne compte pas ici.
mkdir "$racine/telephone"; head -c 24600000 /dev/zero > "$racine/telephone/pigment-telephone-7.apk"
TELEPHONE_DOSSIER="$racine/telephone" ADRESSE_ECOUTE=0.0.0.0:$port_serveur "$binaire" > "$racine/serveur.log" 2>&1 &
pid_serveur=$!
cd bureau
[ -d node_modules ] || npm ci --no-audit --no-fund >/dev/null
npm run --silent verifier >/dev/null
npm run --silent build >/dev/null
PIGMENT_SERVEUR=http://127.0.0.1:$port_serveur ./node_modules/.bin/vite preview --bypass-lock --host 127.0.0.1 --port $port_interface \
  > "$racine/interface.log" 2>&1 &
pid_interface=$!
for _ in $(seq 1 50); do
  curl -sf -m 10 -o /dev/null "http://127.0.0.1:$port_interface/" && break
  sleep 0.2
done

echo "--- parcours"
PIGMENT_URL=http://127.0.0.1:$port_interface PIGMENT_CLE="$cle" \
  PIGMENT_IDENTIFIANT=622000111 PIGMENT_MOT_DE_PASSE=rentree2026 \
  PIGMENT_CLOUD=http://127.0.0.1:$port_cloud PIGMENT_CLOUD_CLE="$cle_cloud" PIGMENT_CLOUD_PID="$pid_cloud" \
  PIGMENT_BASE_ESSAI="$DATABASE_URL" PIGMENT_SERVEUR=http://127.0.0.1:$port_serveur \
  PIGMENT_CARTE=rentree PIGMENT_CAPTURES="$captures" node essais/parcours.mjs
