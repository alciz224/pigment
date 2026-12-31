#!/usr/bin/env bash
# Construit serveur-ecole.exe pour Windows 10/11 64 bits depuis Linux (D-054), et prépare le
# dossier à copier sur la clé USB : l'exécutable, les scripts et l'application si on la donne.
#   scripts/windows/construire.sh [Pigment_x.y.z_x64-setup.exe]
# Besoins : rustup target add x86_64-pc-windows-gnu ; apt-get install gcc-mingw-w64-x86-64.
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build --release --target x86_64-pc-windows-gnu -p serveur-ecole \
  --config 'target.x86_64-pc-windows-gnu.linker="x86_64-w64-mingw32-gcc"'
sortie=target/pigment-windows
rm -rf "$sortie"; mkdir -p "$sortie"
cp target/x86_64-pc-windows-gnu/release/serveur-ecole.exe scripts/windows/*.ps1 "$sortie"/
cp "scripts/windows/Installer Pigment.cmd" "$sortie"/
cp docs/INSTALLER.md "$sortie"/LISEZMOI.txt
cp docs/EXPLOITATION.md "$sortie"/EXPLOITATION.txt
if [ -n "${1:-}" ]; then cp "$1" "$sortie"/; fi
echo "Prêt : $sortie (à copier sur le PC de l'école)"
