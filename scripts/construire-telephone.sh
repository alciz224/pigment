#!/usr/bin/env bash
# Construit l'application des enseignants à donner aux écoles (D-120) : un seul fichier, pour tous
# les téléphones Android (7 et plus, 32 et 64 bits).
#   scripts/construire-telephone.sh [dossier où le poser, défaut target/telephone]
# Il faut Flutter et le SDK d'Android (ANDROID_HOME).
#
# PIGMENT_CLE_TELEPHONE  le fichier de la clé (scripts/cle-telephone.sh), avec
# PIGMENT_CLE_MOT_DE_PASSE  son mot de passe. Donne `pigment-telephone-<numéro>.apk`, que
#   l'installateur pose sur le serveur de l'école. Sans elle : `pigment-telephone-essai-<numéro>.apk`,
#   une application d'essai, à part, qu'aucune école ne distribue.
# PIGMENT_NUMERO  un autre numéro ; PIGMENT_PROCESSEURS  d'autres téléphones (android-x64 : simulés).
set -euo pipefail
cd "$(dirname "$0")/.."
sortie=$(realpath -m "${1:-target/telephone}")
# Le numéro grandit tout seul, et redonne le même pour le même code : les minutes écoulées entre le
# 1er janvier 2026 et le dernier commit. Android refuse de revenir à un numéro plus petit.
quand=$(git log -1 --format=%ct)
numero="${PIGMENT_NUMERO:-$(((quand - 1767225600) / 60))}"
nom=$(date -u -d "@$quand" +%Y.%-m.%-d)
genre=-essai
if [ -n "${PIGMENT_CLE_TELEPHONE:-}" ]; then
  genre=
  PIGMENT_CLE_TELEPHONE=$(realpath "$PIGMENT_CLE_TELEPHONE"); export PIGMENT_CLE_TELEPHONE
  [ -f "$PIGMENT_CLE_TELEPHONE" ] && [ -n "${PIGMENT_CLE_MOT_DE_PASSE:-}" ] || { echo "Clé ou mot de passe absent" >&2; exit 2; }
fi
(cd telephone && flutter build apk --release --target-platform "${PIGMENT_PROCESSEURS:-android-arm64,android-arm}" \
  --build-number "$numero" --build-name "$nom")
apk=telephone/build/app/outputs/flutter-apk/app-release.apk
if [ -z "$genre" ]; then
  # Signée par une autre clé, elle ne se mettrait jamais à jour dans les écoles : on ne la donne pas.
  outils=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
  empreinte=$("$outils/apksigner" verify --print-certs "$apk" | sed -n 's/.*certificate SHA-256 digest: //p' | head -1)
  attendue=$(cat telephone/cle.sha256 2>/dev/null || true)
  if [ "$empreinte" != "$attendue" ]; then
    echo "Cette clé n'est pas celle des écoles (telephone/cle.sha256 : ${attendue:-absent})." >&2
    echo "Son empreinte : $empreinte" >&2; exit 1
  fi
fi
mkdir -p "$sortie"
rm -f "$sortie"/pigment-telephone-*.apk
cp "$apk" "$sortie/pigment-telephone$genre-$numero.apk"
echo "Prêt : $sortie/pigment-telephone$genre-$numero.apk ($(($(stat -c %s "$apk") / 1000000)) Mo, version $nom)"
