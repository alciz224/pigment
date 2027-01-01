#!/usr/bin/env bash
# Crée, une seule fois, la clé qui signe l'application des enseignants (D-120).
#   scripts/cle-telephone.sh <dossier, hors du dépôt>
# Android n'accepte une mise à jour que signée par la même clé. La perdre : plus aucune mise à jour,
# chaque téléphone désinstalle et recommence. Se la faire voler : quelqu'un peut fabriquer une fausse
# mise à jour. Donc deux copies, chez deux personnes de confiance, jamais dans ce dépôt (il est public).
set -euo pipefail
dossier="${1:?Où ranger la clé (un dossier hors du dépôt)}"
ici="$(cd "$(dirname "$0")/.." && pwd)"
umask 077
dossier=$(realpath -m "$dossier")
case "$dossier/" in "$ici"/*) echo "Pas dans le dépôt : il est public." >&2; exit 2 ;; esac
mkdir -p "$dossier"
if git -C "$dossier" rev-parse --is-inside-work-tree >/dev/null 2>&1; then echo "Pas dans un dépôt Git." >&2; exit 2; fi
cle="$dossier/pigment-telephone.p12"
[ ! -e "$cle" ] || { echo "Une clé est déjà là : $cle. Elle ne se refait pas." >&2; exit 2; }
CLE_SECRET=$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 32); export CLE_SECRET
# Cent ans : une clé expirée ne signe plus rien.
keytool -genkeypair -alias pigment -keyalg RSA -keysize 4096 -validity 36500 -storetype PKCS12 \
  -dname "CN=Pigment" -keystore "$cle" -storepass:env CLE_SECRET >/dev/null 2>&1
printf '%s\n' "$CLE_SECRET" > "$dossier/mot-de-passe.txt"
base64 -w0 "$cle" > "$dossier/pigment-telephone.p12.base64"
empreinte=$(keytool -list -v -alias pigment -keystore "$cle" -storepass:env CLE_SECRET 2>/dev/null \
  | sed -n 's/.*SHA256: //p' | head -1 | tr -d ':' | tr 'A-F' 'a-f')
[ "${#empreinte}" = 64 ] || { echo "Empreinte illisible" >&2; exit 1; }
printf '%s\n' "$empreinte" > "$dossier/cle.sha256"
cat <<EOF
Clé créée dans $dossier
  pigment-telephone.p12, mot-de-passe.txt : à garder en deux copies, à deux endroits.
  cle.sha256 : son empreinte, publique. À copier dans telephone/cle.sha256 et à commiter.
Pour que GitHub construise l'application des écoles, deux secrets du dépôt
(Settings, Secrets and variables, Actions, New repository secret) :
  PIGMENT_CLE_TELEPHONE_BASE64 : le contenu de pigment-telephone.p12.base64
  PIGMENT_CLE_MOT_DE_PASSE     : le contenu de mot-de-passe.txt
EOF
