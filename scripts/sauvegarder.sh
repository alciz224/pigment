#!/usr/bin/env bash
# Sauvegarde la base d'un serveur Pigment (D-053) — lancé par le minuteur systemd, ou à la main.
#
#   DATABASE_URL=... PIGMENT_SAUVEGARDES=/dossier ./scripts/sauvegarder.sh
#
# Écrit `pigment-<base>-AAAAMMJJ-HHMMSS.dump` (format personnalisé de pg_dump, compressé),
# vérifie qu'il se relit (pg_restore --list), puis garde les PIGMENT_GARDER plus récentes
# (défaut 30). PIGMENT_COPIE (facultatif) : un second dossier, par exemple une clé USB
# montée, où la sauvegarde est aussi copiée si le dossier existe.
#
# La sauvegarde hors de l'école est le cloud lui-même (synchronisation, restauration D-025) ;
# celle-ci protège contre une panne du disque ou une erreur, même sans Internet.
set -euo pipefail

: "${DATABASE_URL:?DATABASE_URL absente}"
dossier="${PIGMENT_SAUVEGARDES:?PIGMENT_SAUVEGARDES absente}"
garder="${PIGMENT_GARDER:-30}"
mkdir -p "$dossier"

base="${DATABASE_URL##*/}"
base="${base%%\?*}"
fichier="$dossier/pigment-$base-$(date +%Y%m%d-%H%M%S).dump"
partiel="$fichier.partiel"

pg_dump --format=custom --compress=6 --no-owner --file="$partiel" "$DATABASE_URL"
pg_restore --list "$partiel" >/dev/null
mv "$partiel" "$fichier"
echo "Sauvegarde : $fichier ($(du -h "$fichier" | cut -f1))"

if [ -n "${PIGMENT_COPIE:-}" ] && [ -d "$PIGMENT_COPIE" ]; then
  cp "$fichier" "$PIGMENT_COPIE/" && echo "Copie : $PIGMENT_COPIE"
fi

# Les plus anciennes au-delà de PIGMENT_GARDER.
ls -1t "$dossier"/pigment-"$base"-*.dump 2>/dev/null | tail -n +"$((garder + 1))" | while read -r vieux; do
  rm -f -- "$vieux"
done
