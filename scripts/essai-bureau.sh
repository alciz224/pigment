#!/usr/bin/env bash
# Essai de bout en bout de l'application du bureau (D-059) : une école neuve (installation,
# poste inscrit), un vrai serveur d'école, l'interface construite, puis le parcours dans un
# vrai navigateur (relier le poste, refus en français, connexion, « Aujourd'hui », menu,
# déconnexion). Ne touche à aucune base du projet.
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
base=pigment_essai_bureau
port_serveur=18090
port_interface=14173
racine=$(mktemp -d)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
nettoyer() {
  [ -n "${pid_serveur:-}" ] && kill "$pid_serveur" 2>/dev/null || true
  [ -n "${pid_interface:-}" ] && kill "$pid_interface" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
echec() { echo "--- journal du serveur"; tail -20 "$racine/serveur.log" 2>/dev/null || true
         echo "--- journal de l'interface"; tail -20 "$racine/interface.log" 2>/dev/null || true; }
trap 'statut=$?; [ $statut -ne 0 ] && echec; nettoyer; exit $statut' EXIT
admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
admin "CREATE DATABASE $base OWNER school" >/dev/null
export DATABASE_URL="postgres://school:school@localhost:5432/$base"

echo "--- école neuve et poste inscrit"
cat > "$racine/installation.json" <<'JSON'
{"nom_ecole": "École de l'essai", "statut_juridique": "prive", "type_enseignement": "general",
 "cycles": ["PRIMAIRE"], "localite": null, "directeur_nom": "Camara",
 "directeur_prenom": "Fanta", "directeur_identifiant": "622000999",
 "directeur_mot_de_passe": "essai-bureau-2026"}
JSON
"$binaire" installer "$racine/installation.json" >/dev/null
cle=$(echo "essai-bureau-2026" | "$binaire" inscrire-poste 622000999 E01 "Poste de l'essai" \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle" ] || { echo "ÉCHEC : pas de clé de poste"; exit 1; }

echo "--- serveur d'école et interface"
ADRESSE_ECOUTE=127.0.0.1:$port_serveur "$binaire" > "$racine/serveur.log" 2>&1 &
pid_serveur=$!
cd bureau
[ -d node_modules ] || npm ci --no-audit --no-fund >/dev/null
npm run --silent verifier >/dev/null
npm run --silent build >/dev/null
PIGMENT_SERVEUR=http://127.0.0.1:$port_serveur ./node_modules/.bin/vite preview --bypass-lock --host 127.0.0.1 --port $port_interface \
  > "$racine/interface.log" 2>&1 &
pid_interface=$!
for _ in $(seq 1 50); do
  curl -sf -o /dev/null "http://127.0.0.1:$port_interface/" && break
  sleep 0.2
done

echo "--- parcours"
PIGMENT_URL=http://127.0.0.1:$port_interface PIGMENT_CLE="$cle" \
  PIGMENT_IDENTIFIANT=622000999 PIGMENT_MOT_DE_PASSE=essai-bureau-2026 \
  PIGMENT_CARTE=rentree PIGMENT_CAPTURES="$captures" node essais/parcours.mjs
