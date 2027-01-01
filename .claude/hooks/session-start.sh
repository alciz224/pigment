#!/bin/bash
# Démarrage d'une session Claude Code dans le cloud : PostgreSQL prêt, dépendances Rust
# compilées, et rappel de la méthode du projet (CLAUDE.md).
set -euo pipefail

if [ "${CLAUDE_CODE_REMOTE:-}" != "true" ]; then
  exit 0
fi

cd "${CLAUDE_PROJECT_DIR:-.}"

# PostgreSQL 16 et ses extensions (citext, btree_gist, pg_trgm sont dans contrib), seulement s'il manque.
if ! dpkg -s postgresql-16 >/dev/null 2>&1; then
  apt-get update
  DEBIAN_FRONTEND=noninteractive apt-get install -y postgresql-16 postgresql-contrib-16
fi

# PowerShell 7, pour l'essai des scripts Windows (D-053 : les deux systèmes sont maintenus).
if ! command -v pwsh >/dev/null 2>&1; then
  deb=$(mktemp --suffix=.deb)
  if curl -sSLf -o "$deb" https://github.com/PowerShell/PowerShell/releases/download/v7.4.6/powershell_7.4.6-1.deb_amd64.deb; then
    dpkg -i "$deb" >/dev/null 2>&1 || DEBIAN_FRONTEND=noninteractive apt-get install -f -y -q >/dev/null 2>&1 || true
  fi
  rm -f "$deb"
fi

# Caddy, le relais HTTPS du cloud, pour l'essai du portail (D-118).
if ! command -v caddy >/dev/null 2>&1; then
  { apt-get update -q; DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends caddy; } >/dev/null 2>&1 || true
fi

# À chaque session, et d'abord : la base démarre (le conteneur peut l'avoir arrêtée) et .env existe.
./scripts/dev-db.sh

# Compilation des dépendances et des tests, seulement si le verrou Cargo ou la chaîne a changé.
# Un échec (disque plein, réseau) se dit, il n'empêche pas la session.
hashes=target/.session-start.sha256
if ! sha256sum --check --status "$hashes" 2>/dev/null; then
  rm -f "$hashes"
  if cargo test --workspace --no-run --quiet; then
    sha256sum .claude/hooks/session-start.sh Cargo.toml Cargo.lock rust-toolchain.toml crates/*/Cargo.toml > "$hashes" || rm -f "$hashes"
  else
    echo "La compilation du démarrage a échoué : à relancer (cargo test --workspace --no-run)."
  fi
fi

if [ -n "${CLAUDE_ENV_FILE:-}" ] && [ -f .env ]; then
  grep -E '^(DATABASE_URL|TEST_DATABASE_URL|RUST_LOG)=' .env | sed 's/^/export /' >> "$CLAUDE_ENV_FILE"
fi

cat <<'MSG'
Rappel (CLAUDE.md) : lire docs/PROGRESS.md (état, prochaine tâche) puis docs/DECISIONS.md.
Référence métier : alciz224/scolaire-guinee (règles métier seulement, D-007) — skill /reference.
Avant de coder : « Règles tirées » de docs/ERREURS.md.
Skills du projet : /tranche-service, /nouvelle-table, /reference, /fin-etape, /registre-erreurs.
MSG
