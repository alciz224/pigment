#!/usr/bin/env bash
# La première installation depuis l'application (D-117), dans un vrai navigateur contre un vrai
# serveur d'école sur une base vide : créer l'école (directeur présent, puis absent avec un
# code), relier de nouveau l'ordinateur du serveur, ouvrir chaque entrée du menu.
#   scripts/essai-premiere.sh [binaire] [dossier-des-captures]
set -euo pipefail
cd "$(dirname "$0")/.."
binaire="$(realpath "${1:-target/debug/serveur-ecole}")"
captures="${2:-}"
if ! command -v node >/dev/null || ! command -v npm >/dev/null; then
  echo "ESSAI DE LA PREMIÈRE INSTALLATION SAUTÉ : Node.js absent."
  exit 0
fi
base=pigment_essai_premiere
port_serveur=18094
port_interface=14175
racine=$(mktemp -d)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
arreter() {
  if [ -n "${pid_serveur:-}" ]; then kill "$pid_serveur" 2>/dev/null || true; wait "$pid_serveur" 2>/dev/null || true; fi
  pid_serveur=
}
nettoyer() {
  arreter
  [ -n "${pid_interface:-}" ] && kill "$pid_interface" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
trap 'statut=$?; [ $statut -ne 0 ] && { tail -n 20 "$racine"/*.log 2>/dev/null || true; }; nettoyer; exit $statut' EXIT
# Une base neuve et le serveur, comme juste après l'installateur.
ordinateur_neuf() {
  arreter
  # Un serveur resté d'un essai interrompu répondrait à la place du nôtre (E-278).
  if curl -s -m 10 -o /dev/null "http://127.0.0.1:$port_serveur/"; then echo "ÉCHEC : le port $port_serveur est déjà pris"; exit 1; fi
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  admin "CREATE DATABASE $base OWNER school" >/dev/null
  DATABASE_URL="postgres://school:school@localhost:5432/$base" ADRESSE_ECOUTE=0.0.0.0:$port_serveur \
    "$binaire" > "$racine/serveur.log" 2>&1 &
  pid_serveur=$!
  for _ in $(seq 1 100); do curl -sf -m 10 "http://127.0.0.1:$port_serveur/sante" >/dev/null && return; sleep 0.2; done
  echo "ÉCHEC : le serveur ne démarre pas"; exit 1
}
parcours() { PIGMENT_URL=http://127.0.0.1:$port_interface PIGMENT_CAPTURES="$captures" PIGMENT_SCENARIO=$1 node bureau/essais/premiere.mjs; }

ordinateur_neuf
( cd bureau; [ -d node_modules ] || npm ci --no-audit --no-fund >/dev/null; npm run --silent build >/dev/null )
( cd bureau; PIGMENT_SERVEUR=http://127.0.0.1:$port_serveur exec ./node_modules/.bin/vite preview --bypass-lock --host 127.0.0.1 --port $port_interface ) \
  > "$racine/interface.log" 2>&1 &
pid_interface=$!
for _ in $(seq 1 50); do curl -sf -m 10 -o /dev/null "http://127.0.0.1:$port_interface/" && break; sleep 0.2; done

# Par l'adresse du réseau, comme depuis un téléphone du Wi-Fi : la création est refusée.
reseau=$(hostname -I | tr ' ' '\n' | grep -m1 '\.' || true)
if [ -n "$reseau" ]; then
  dit=$(curl -s -m 10 -X POST -H "X-Heure-Appareil: $(date -u +%Y-%m-%dT%H:%M:%SZ)" -d '{}' "http://$reseau:$port_serveur/bureau/installation")
  echo "$dit" | grep -q SUR_LE_SERVEUR_SEULEMENT || { echo "ÉCHEC : ouverte au réseau : $dit"; exit 1; }
  echo "- depuis le réseau de l'école : refusé"
fi
parcours directeur
parcours retour
ordinateur_neuf
parcours code
