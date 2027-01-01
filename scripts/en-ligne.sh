#!/usr/bin/env bash
# Met le cloud et le portail des familles en ligne, en une commande, sur une machine louée neuve
# (Ubuntu 24.04, 2 processeurs, 4 Go de mémoire) — D-118.
#
#   sudo ./scripts/en-ligne.sh familles.exemple.gn [--essai]
#
# Le nom doit mener à cette machine, et ses ports 80 et 443 être ouverts. Construit le programme ici
# même (une dizaine de minutes), puis l'installe avec `installer.sh` : PostgreSQL, service, sauvegardes,
# relais HTTPS, certificat. Relancer la même commande met à jour (après `git pull`).
#   --essai : ajoute une école **inventée** et ses familles, et donne le papier d'un parent : de quoi
#             ouvrir le portail sur un vrai téléphone. Jamais sur un cloud qui sert de vraies écoles.
#   auto --essai : sans avoir de nom. L'adresse se tire du numéro de la machine, par sslip.io, un service
#             gratuit qui fait mener 51-75-1-2.sslip.io à 51.75.1.2. Pour un essai seulement.
set -euo pipefail
cd "$(dirname "$0")/.."
adresse="${1:-}"
essai="${2:-}"
if [ -z "$adresse" ] || { [ -n "$essai" ] && [ "$essai" != --essai ]; }; then
  echo "Usage : sudo $0 <adresse, comme familles.exemple.gn> [--essai]" >&2; exit 2
fi
if [ "$adresse" = auto ]; then
  [ -n "$essai" ] || { echo "« auto » ne sert qu'aux essais : une école a besoin d'un nom à elle." >&2; exit 2; }
  numero=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
  case "$numero" in
    ""|10.*|127.*|192.168.*|100.6[4-9].*|100.[7-9]?.*|100.1[01]?.*|100.12[0-7].*|172.1[6-9].*|172.2?.*|172.3[01].*)
      echo "Cette machine ne connaît pas son numéro public (${numero:-aucun}) : donner l'adresse." >&2; exit 2 ;;
  esac
  adresse="${numero//./-}.sslip.io"
fi
[ "$(id -u)" = 0 ] || { echo "À lancer en administrateur : sudo $0 $*" >&2; exit 2; }
command -v apt-get >/dev/null || { echo "Il faut Ubuntu 24.04." >&2; exit 2; }
etape() { echo "==> $*"; }
# Une machine neuve lance elle-même ses mises à jour : on attend son tour au lieu d'échouer.
installer_paquets() { DEBIAN_FRONTEND=noninteractive apt-get -o DPkg::Lock::Timeout=600 install -y -q "$@" >/dev/null; }
# Lancé au premier démarrage par l'hébergeur, rien ne dit où est le dossier de l'administrateur.
export HOME="${HOME:-/root}"

etape "Outils"
apt-get -o DPkg::Lock::Timeout=600 update -q >/dev/null
installer_paquets build-essential pkg-config curl ca-certificates xz-utils
# Construire demande de la mémoire : une petite machine emprunte au disque, de nouveau après chaque
# redémarrage (le cloud, lui, n'en a pas besoin pour servir).
if [ "$(awk '/^(MemTotal|SwapTotal)/ {t += $2} END {print int(t / 1024)}' /proc/meminfo)" -lt 5500 ] && ! grep -q '^/swap-pigment ' /proc/swaps; then
  { [ -e /swap-pigment ] || { fallocate -l 4G /swap-pigment && chmod 600 /swap-pigment && mkswap -q /swap-pigment; }; } && swapon /swap-pigment \
    || { rm -f /swap-pigment; echo "Pas de mémoire d'appoint sur cette machine : on continue sans." >&2; }
fi
if ! command -v cargo >/dev/null; then
  installer_paquets rustup
  rustup default stable >/dev/null 2>&1
fi
# Le portail demande un Node.js récent ; celui d'Ubuntu 24.04 ne l'est pas. Ses empreintes sont vérifiées.
outils=/opt/pigment-outils
if ! node -e 'process.exit(+process.versions.node.split(".")[0] >= 22 ? 0 : 1)' 2>/dev/null; then
  if [ ! -x "$outils/node/bin/node" ]; then
    case "$(uname -m)" in x86_64) puce=x64 ;; aarch64) puce=arm64 ;; *) echo "Processeur inconnu : $(uname -m)" >&2; exit 2 ;; esac
    temporaire=$(mktemp -d)
    source=https://nodejs.org/dist/latest-v22.x
    curl -fsSL --connect-timeout 20 --retry 3 "$source/SHASUMS256.txt" -o "$temporaire/SHASUMS256.txt"
    archive=$(grep -o "node-v22[^ ]*-linux-$puce.tar.xz" "$temporaire/SHASUMS256.txt")
    curl -fsSL --connect-timeout 20 --retry 3 "$source/$archive" -o "$temporaire/$archive"
    (cd "$temporaire" && grep " $archive\$" SHASUMS256.txt | sha256sum --check --quiet)
    mkdir -p "$outils/node"
    tar -xJf "$temporaire/$archive" -C "$outils/node" --strip-components=1
    rm -rf "$temporaire"
  fi
  export PATH="$outils/node/bin:$PATH"
fi

etape "Construction du cloud (le plus long)"
export SQLX_OFFLINE=true
cibles=(-p serveur-cloud --bin serveur-cloud)
[ -z "$essai" ] || cibles+=(-p synchro --test famille_d_essai)
# Mesuré : une tâche peut demander 3,5 Go. Deux à la fois sur une machine de 4 Go, et tout s'étouffe.
memoire=$(sed -n 's/^MemTotal: *\([0-9]*\) kB/\1/p' /proc/meminfo)
taches=$((memoire / 1024 / 3500)); processeurs=$(nproc)
[ "$taches" -ge 1 ] || taches=1
[ "$taches" -le "$processeurs" ] || taches=$processeurs
# Cargo dit lui-même où il range le programme de l'école d'essai : cela change d'une version à l'autre.
construit=$(cargo build -j"$taches" --release --locked --message-format=json-render-diagnostics "${cibles[@]}")
ecole_essai=$(sed -n 's/.*"executable":"\([^"]*famille_d_essai[^"]*\)".*/\1/p' <<< "$construit" | tail -1)
[ -z "$essai" ] || [ -x "$ecole_essai" ] || { echo "Le programme de l'école d'essai manque." >&2; exit 1; }
etape "Construction du portail"
(cd portail && npm ci --no-audit --no-fund --silent && npm run --silent build >/dev/null)

./scripts/installer.sh cloud target/release/serveur-cloud portail/dist "$adresse"

papiers=/root/pigment-essai.txt
if [ -n "$essai" ] && [ ! -s "$papiers" ]; then
  etape "École d'essai (inventée)"
  curl -sf -m 20 "https://$adresse/sante" >/dev/null \
    || { echo "https://$adresse ne répond pas encore : relancer la même commande une fois le certificat arrivé." >&2; exit 1; }
  base=pigment_ecole_essai
  DATABASE_URL=$(sed -n 's/^DATABASE_URL=//p' /etc/pigment/cloud.env)
  cle=$(serveur-cloud --config /etc/pigment/cloud.env declarer-ecole "Groupe scolaire Kaloum" | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
  # Une base à part : l'école, elle, serait chez elle. Un essai coupé à mi-chemin recommence à neuf.
  for ordre in "DROP DATABASE IF EXISTS $base WITH (FORCE)" "CREATE DATABASE $base OWNER pigment ENCODING 'UTF8' TEMPLATE template0"; do
    su postgres -c "psql -q -v ON_ERROR_STOP=1 -c \"$ordre\"" 2>/dev/null
  done
  dit=$(PIGMENT_BASE_ESSAI="${DATABASE_URL%/*}/$base" PIGMENT_CLOUD="https://$adresse" PIGMENT_CLOUD_CLE="$cle" \
    "$ecole_essai" --ignored --nocapture les_familles) || { echo "$dit" >&2; exit 1; }
  read -r nom code <<< "$(sed -n 's/.*papier: //p' <<< "$dit")"
  umask 077
  cat > "$papiers" <<EOF
L'école est inventée, ses familles aussi.
Sur le téléphone, ouvrir :  https://$adresse
« J'ai un code »
  Nom de connexion :  $nom
  Code :              $code
Puis choisir un mot de passe. Le code ne sert qu'une fois.
EOF
fi
etape "En ligne : https://$adresse"
if [ -n "$essai" ]; then
  cat "$papiers"
  # L'écran de la machine, que l'hébergeur montre dans le navigateur.
  { cat "$papiers" > /dev/tty1; } 2>/dev/null || true
else
  echo "Relier une école : sudo serveur-cloud --config /etc/pigment/cloud.env declarer-ecole \"<nom de l'école>\""
fi
