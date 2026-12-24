#!/usr/bin/env bash
# Phase 8, F3 (D-054) : construit une grosse école par les services (base
# pigment_grosse_ecole, gardée d'un passage à l'autre ; PIGMENT_REBATIR=1 pour la refaire) et
# chronomètre les lectures lourdes contre leurs seuils. Taille : PIGMENT_CLASSES (par niveau,
# 10) et PIGMENT_ELEVES (par classe, 50). Résultats aussi dans target/mesures.txt.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test -q -p coeur --test grosse_ecole -- --ignored --nocapture 2>&1 | tee target/mesures.txt
