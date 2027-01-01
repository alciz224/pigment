#!/usr/bin/env bash
# Lance toute la vérification : PostgreSQL prêt, formatage, clippy, cache SQLx, tests.
set -euo pipefail
cd "$(dirname "$0")/.."
if stat -c '%A %n' scripts/*.sh scripts/windows/*.sh | grep -v '^-rwx'; then echo "Script sans droit d'exécution (chmod +x)"; exit 1; fi
./scripts/dev-db.sh
set -a; . ./.env; set +a
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
# Le cache .sqlx/ doit correspondre aux requêtes et aux migrations (D-016).
./scripts/sqlx-prepare.sh --check
cargo test
# D-053 : installation, refus sans droit, sauvegarde et restauration, de bout en bout.
cargo build -q -p serveur-ecole
./scripts/essai-exploitation.sh target/debug/serveur-ecole
./scripts/windows/essai-windows.sh target/debug/serveur-ecole
# D-059 : l'application du bureau, de bout en bout dans un navigateur, contre un vrai serveur.
./scripts/essai-bureau.sh target/debug/serveur-ecole
# D-117 : un ordinateur neuf, l'école créée depuis l'application, sans commande.
./scripts/essai-premiere.sh target/debug/serveur-ecole
# D-114 : le portail web des familles, servi par un cloud installé pour de vrai, à la taille d'un téléphone.
./scripts/essai-portail.sh
# D-119 : l'application des enseignants, sans serveur puis contre un vrai serveur d'école (sautée sans Flutter).
if command -v flutter >/dev/null; then (cd telephone && flutter pub get >/dev/null && flutter analyze && flutter test); fi
./scripts/essai-application.sh target/debug/serveur-ecole
# La coquille Tauri (hors espace de travail) : seulement si les bibliothèques graphiques sont là.
if pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
  (cd bureau/src-tauri && cargo fmt --check && cargo clippy -q --all-targets -- -D warnings && cargo test -q)
else
  echo "COQUILLE DU BUREAU NON COMPILÉE : webkit2gtk-4.1 absent (voir docs/BUREAU.md)."
fi
