#!/usr/bin/env bash
# Essai de bout en bout du portail web des familles (D-114) : une petite école reliée à un vrai
# cloud, le portail construit et servi par ce cloud, puis le parcours dans un vrai navigateur, à
# la taille d'un téléphone (le papier de l'école, un compte créé soi-même, le code montré à
# l'école, mot de passe oublié, poste partagé). Le cloud est installé dans un dossier vide par
# `installer.sh`, comme pour de vrai, derrière son relais HTTPS (D-118 ; certificat maison).
# Ne touche à aucune base du projet.
#   scripts/essai-portail.sh [dossier-des-captures]
# PIGMENT_MOTEUR=webkit : dans le moteur de l'iPhone au lieu de celui d'Android (il faut le
# WebKit de Playwright). Sans Node.js, l'essai est sauté avec un message (le moteur reste testé).
set -euo pipefail
cd "$(dirname "$0")/.."
captures="${1:-}"
if ! command -v node >/dev/null || ! command -v npm >/dev/null; then
  echo "ESSAI DU PORTAIL SAUTÉ : Node.js absent."
  exit 0
fi
cargo build -q -p serveur-cloud
binaire=target/debug/serveur-cloud
base=pigment_essai_portail
base_cloud=pigment_essai_portail_cloud
port_cloud=18093
adresse=familles.localhost # mène toujours à cette machine, et aucun mandataire ne s'en mêle
port_https=18443
port_http=18480
racine=$(mktemp -d)
admin() { su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""; }
nettoyer() {
  [ -n "${pid_relais:-}" ] && kill "$pid_relais" 2>/dev/null || true
  [ -n "${pid_cloud:-}" ] && kill "$pid_cloud" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  admin "DROP DATABASE IF EXISTS $base_cloud WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
trap 'statut=$?; [ $statut -ne 0 ] && { echo "--- journal du cloud"; tail -20 "$racine/cloud.log" 2>/dev/null || true; tail -n 5 "$racine/relais.log" 2>/dev/null || true; }; nettoyer; exit $statut' EXIT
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
if installer cloud "$binaire" "$racine/vide" 2>/dev/null; then echo "ÉCHEC : un portail vide est installé"; exit 1; fi
if installer ecole "$binaire" portail/dist 2>/dev/null; then echo "ÉCHEC : le portail s'installe à l'école"; exit 1; fi
# D'abord sans le portail, puis avec : une machine déjà en service le reçoit, sa configuration gardée.
installer cloud "$binaire" >/dev/null
configuration="$racine/machine/etc/pigment/cloud.env"
avant=$(cat "$configuration")
for _ in 1 2; do installer cloud "$binaire" portail/dist >/dev/null; done
[ "$(cat "$configuration")" = "$avant
PORTAIL_DOSSIER=/usr/local/share/pigment/portail" ] || { echo "ÉCHEC : configuration du cloud"; exit 1; }
for faux in "https://$adresse" Familles.exemple.gn "$adresse/portail" localhost "$adresse:443" "$adresse {"; do
  if installer cloud "$binaire" portail/dist "$faux" 2>/dev/null; then echo "ÉCHEC : adresse acceptée : $faux"; exit 1; fi
done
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
  curl -sf -m 10 -o /dev/null "http://127.0.0.1:$port_cloud/sante" && break
  sleep 0.2
done

relais() { curl -s -m 10 --noproxy '*' --cacert "$racine/relais/pki/authorities/local/root.crt" --resolve "$adresse:$port_https:127.0.0.1" "$@"; }
if command -v caddy >/dev/null; then
  echo "--- relais HTTPS devant le cloud"
  mkdir -p "$racine/machine/etc/caddy"
  echo ":80 { }" > "$racine/machine/etc/caddy/Caddyfile"
  for _ in 1 2; do PIGMENT_ACME=maison installer cloud "$binaire" portail/dist "$adresse" >/dev/null; done
  [ "$(cat "$racine/machine/etc/caddy/Caddyfile.avant-pigment")" = ":80 { }" ] || { echo "ÉCHEC : réglage d'un autre perdu"; exit 1; }
  # Le même réglage, sur d'autres ports et sans rien écrire hors du dossier de l'essai.
  sed "0,/^{\$/s||{\n\tadmin off\n\tskip_install_trust\n\thttp_port $port_http\n\thttps_port $port_https\n\tstorage file_system $racine/relais|" \
    "$racine/machine/etc/caddy/Caddyfile" > "$racine/Caddyfile"
  caddy run --adapter caddyfile --config "$racine/Caddyfile" > "$racine/relais.log" 2>&1 &
  pid_relais=$!
  for _ in $(seq 1 50); do relais -f -o /dev/null "https://$adresse:$port_https/sante" 2>/dev/null && break; sleep 0.2; done
  url="https://$adresse:$port_https"
  relais -D "$racine/entetes" -o /dev/null -H 'Accept-Encoding: gzip' "$url/"
  for attendu in 'strict-transport-security: max-age=31536000' 'content-security-policy: default-src' 'content-encoding: gzip' 'cache-control: no-store'; do
    grep -qi "^$attendu" "$racine/entetes" || { echo "ÉCHEC : il manque « $attendu »"; cat "$racine/entetes"; exit 1; }
  done
  [ "$(curl -s -m 10 -o /dev/null -w '%{http_code}' -H "Host: $adresse" "http://127.0.0.1:$port_http/")" = 308 ] \
    || { echo "ÉCHEC : http ne mène pas à https"; exit 1; }
  # Le cloud voit l'adresse de qui demande, celle que le relais a vue et non celle qu'il prétend.
  relais -o /dev/null -H 'X-Forwarded-For: 9.9.9.9' -H 'Content-Type: application/json' \
    -d '{"identifiant":"622999998","mot_de_passe":"x"}' "$url/portail/session"
  vu=$(psql "$DATABASE_URL" -qtAXc "SELECT reseau FROM tentative_connexion WHERE identifiant = '+224622999998'")
  [ "$vu" = 127.0.0.1 ] || { echo "ÉCHEC : réseau vu par le cloud : « $vu »"; exit 1; }
else
  echo "RELAIS HTTPS NON ESSAYÉ : Caddy absent (apt-get install caddy)."
  url="http://127.0.0.1:$port_cloud"
fi

echo "--- petite école, ses familles, première synchronisation"
export PIGMENT_CLOUD="http://127.0.0.1:$port_cloud" PIGMENT_CLOUD_CLE="$cle_cloud"
cargo test -q -p synchro --test famille_d_essai -- --ignored --nocapture les_familles \
  > "$racine/ecole.log" 2>&1 || { cat "$racine/ecole.log"; exit 1; }
papier=$(sed -n 's/.*papier: //p' "$racine/ecole.log")
[ -n "$papier" ] || { echo "ÉCHEC : pas de papier"; cat "$racine/ecole.log"; exit 1; }

echo "--- parcours (${PIGMENT_MOTEUR:-chromium})"
cd portail
PIGMENT_URL="$url" PIGMENT_PAPIER="$papier" PIGMENT_JOURNAL="$racine/cloud.log" \
  PIGMENT_BASE_CLOUD="$DATABASE_URL" PIGMENT_CLOUD_PID="$pid_cloud" PIGMENT_CAPTURES="$captures" \
  node essais/parcours.mjs
