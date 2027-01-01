#!/usr/bin/env bash
# Prépare le dossier à copier sur la clé USB d'une école Windows (D-117) : le serveur,
# l'application, les scripts et la marche à suivre.
#   scripts/windows/construire.sh <serveur-ecole.exe> <Pigment_x.y.z_x64-setup.exe> [pigment-telephone-….apk] [dossier]
# Les deux programmes se construisent **sous Windows** (.github/workflows/installation.yml le fait à
# chaque changement) : `cargo build --release -p serveur-ecole`, et dans bureau/ `npm run tauri
# build`. Construit depuis Linux, le serveur s'arrêtait sur un vrai Windows (E-275).
set -euo pipefail
serveur=$(realpath "${1:?serveur-ecole.exe}"); application=$(realpath "${2:?Pigment_…-setup.exe}")
telephone=
case "${3:-}" in *.apk) telephone=$(realpath "$3"); shift ;; esac
sortie=$(realpath -m "${3:-$(dirname "$0")/../../target/pigment-windows}")
cd "$(dirname "$0")/../.."
[ -f "$serveur" ] && [ -f "$application" ] || { echo "Programme introuvable" >&2; exit 2; }
rm -rf "$sortie"; mkdir -p "$sortie"
cp "$serveur" "$sortie/serveur-ecole.exe"
cp "$application" "scripts/windows/Installer Pigment.cmd" "$sortie"/
for f in installer-tout installer lancer sauvegarder restaurer; do cp "scripts/windows/$f.ps1" "$sortie"/; done
if [ -n "$telephone" ]; then
  # D-120 : l'application des enseignants, signée pour les écoles ; jamais une application d'essai.
  [[ "$(basename "$telephone")" =~ ^pigment-telephone-[0-9]+\.apk$ ]] || { echo "Pas l'application des écoles : $telephone" >&2; exit 2; }
  cp "$telephone" "$sortie"/
fi
cp docs/INSTALLER.md "$sortie"/LISEZMOI.txt
cp docs/EXPLOITATION.md "$sortie"/EXPLOITATION.txt
echo "Prêt : $sortie (à copier sur le PC de l'école)"
