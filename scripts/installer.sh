#!/usr/bin/env bash
# Installe un serveur Pigment sur une machine Linux (Ubuntu 24.04 ; il faut PostgreSQL 16) — D-053.
#
#   sudo ./scripts/installer.sh ecole <binaire serveur-ecole> [Pigment_….deb] [pigment-telephone-….apk]
#   sudo ./scripts/installer.sh cloud <binaire serveur-cloud> [dossier du portail web construit] [adresse]
#
# Fait, sans rien écraser de ce qui existe déjà (relançable) :
#   1. PostgreSQL 16 (paquet de la distribution) s'il manque, démarré ;
#   2. le rôle `pigment` avec un mot de passe tiré au hasard, et son droit de mode réplique
#      (réception d'une synchronisation, D-024 point 4) ; la base `pigment_<serveur>` ;
#   3. le binaire dans /usr/local/bin, la configuration dans /etc/pigment/<serveur>.env
#      (lisible par root et le service seulement) ; pour le cloud, le portail web des familles
#      (`portail/dist`, D-114) dans /usr/local/share/pigment/portail ; pour l'école, l'application
#      du bureau si on donne son paquet : elle s'ouvre sur « Créer votre école » (D-117), et celle
#      des enseignants, que le serveur donnera à leurs téléphones (D-120), dans
#      /usr/local/share/pigment/telephone ;
#   4. le service systemd `pigment-<serveur>` (migrations appliquées au démarrage, ménage
#      chaque heure) et la sauvegarde quotidienne (`pigment-sauvegarde-<serveur>.timer`) ;
#   5. pour le cloud, si on donne son adresse (familles.exemple.gn) : le relais HTTPS (Caddy, paquet
#      de la distribution, D-118), qui demande et renouvelle seul le certificat. Le nom doit mener à
#      cette machine, et ses ports 80 et 443 être ouverts.
#
# Variables facultatives :
#   PIGMENT_RACINE   préfixe des fichiers écrits (essai : un dossier vide ; défaut /)
#   PIGMENT_SANS_SYSTEMD=1   n'installe ni n'active les services (essai, conteneur)
#   PIGMENT_PG_ADMIN commande pour parler à PostgreSQL en administrateur
#                    (défaut : su postgres -c psql)
#   ADRESSE_ECOUTE   défaut 0.0.0.0:8080 pour l'école (le réseau de l'école), 127.0.0.1:8080
#                    pour le cloud (derrière un relais HTTPS)
#   PIGMENT_BASE     nom de la base (défaut pigment_<serveur>)
#   PIGMENT_SAUVEGARDES dossier des sauvegardes (défaut /var/lib/pigment/sauvegardes)
#   PIGMENT_ACME     qui signe le certificat du cloud, pour les essais seulement : `maison` (le relais
#                    lui-même, aucun navigateur n'y croit) ou l'adresse d'une autorité d'essai
set -euo pipefail

serveur="${1:-}"
binaire="${2:-}"
portail=
application=
telephone=
adresse=
if [ "$serveur" = ecole ]; then
  # Chacune se reconnaît à son nom : l'ordre ne compte pas.
  for f in "${@:3}"; do case "$f" in *.apk) telephone="$f" ;; *) application="$f" ;; esac; done
else
  portail="${3:-}"; adresse="${4:-}"
fi
case "$serveur" in
  ecole|cloud) ;;
  *) echo "Usage : $0 ecole <binaire> [application.deb] [application.apk] | cloud <binaire> [portail] [adresse]" >&2; exit 2 ;;
esac
if [ -n "$application" ]; then
  case "$application" in
    *.deb) [ -f "$application" ] || { echo "Application introuvable : $application" >&2; exit 2; } ;;
    *) echo "L'application du bureau est un paquet .deb : $application (le portail web des familles, lui, est servi par le cloud)." >&2; exit 2 ;;
  esac
fi
if [ -n "$telephone" ]; then
  # Une application d'essai (pigment-telephone-essai-….apk) ne se donne pas à une école.
  [[ "$(basename "$telephone")" =~ ^pigment-telephone-[0-9]+\.apk$ ]] && [ -s "$telephone" ] \
    || { echo "L'application des téléphones est un fichier pigment-telephone-<numéro>.apk : $telephone" >&2; exit 2; }
fi
if [ -n "$portail" ]; then
  [ -f "$portail/index.html" ] || { echo "Portail web introuvable (pas d'index.html) : $portail" >&2; exit 2; }
fi
if [ -n "$adresse" ]; then
  # Un nom, comme il s'écrit sur le papier des familles : ni https://, ni chemin, ni port.
  if [ "${#adresse}" -gt 253 ] || ! [[ "$adresse" =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9-]*[a-z0-9]$ ]]; then
    echo "Adresse du cloud : un nom en minuscules, comme familles.exemple.gn (reçu : $adresse)" >&2; exit 2
  fi
fi
[ -x "$binaire" ] || { echo "Binaire introuvable ou non exécutable : $binaire" >&2; exit 2; }

racine="${PIGMENT_RACINE:-}"
base="${PIGMENT_BASE:-pigment_${serveur}}"
role="pigment"
sauvegardes="${PIGMENT_SAUVEGARDES:-/var/lib/pigment/sauvegardes}"
if [ "$serveur" = ecole ]; then
  ecoute="${ADRESSE_ECOUTE:-0.0.0.0:8080}"
else
  ecoute="${ADRESSE_ECOUTE:-127.0.0.1:8080}"
fi
ici="$(cd "$(dirname "$0")" && pwd)"

etape() { echo "==> $*"; }

# 1. PostgreSQL --------------------------------------------------------------------------
if ! command -v psql >/dev/null 2>&1; then
  etape "Installation de PostgreSQL"
  apt-get update -q
  apt-get install -y -q postgresql
fi
if [ -z "${PIGMENT_SANS_SYSTEMD:-}" ] && command -v systemctl >/dev/null 2>&1; then
  systemctl enable --now postgresql >/dev/null
elif command -v pg_ctlcluster >/dev/null 2>&1; then
  pg_ctlcluster 16 main start 2>/dev/null || true
fi
for _ in $(seq 1 30); do pg_isready -q -h localhost && break; sleep 1; done
pg_isready -q -h localhost || { echo "PostgreSQL ne répond pas." >&2; exit 1; }
version=$(psql --version | sed -E 's/[^0-9]*([0-9]+).*/\1/')
[ "$version" -ge 16 ] || { echo "PostgreSQL $version : il faut la version 16 au moins." >&2; exit 1; }

admin() {
  if [ -n "${PIGMENT_PG_ADMIN:-}" ]; then
    $PIGMENT_PG_ADMIN -v ON_ERROR_STOP=1 -tAc "$1"
  else
    su postgres -c "psql -v ON_ERROR_STOP=1 -tAc \"$1\""
  fi
}

# 2. Rôle, droit, base ---------------------------------------------------------------------
configuration="$racine/etc/pigment/$serveur.env"
mkdir -p "$(dirname "$configuration")"
if [ -f "$configuration" ]; then
  etape "Configuration existante gardée : $configuration"
  # shellcheck disable=SC1090
  . "$configuration"
else
  mot_de_passe=$(head -c 24 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 32)
  DATABASE_URL="postgres://$role:$mot_de_passe@localhost:5432/$base"
  if [ "$(admin "SELECT 1 FROM pg_roles WHERE rolname = '$role'")" = 1 ]; then
    admin "ALTER ROLE $role WITH LOGIN PASSWORD '$mot_de_passe'" >/dev/null
  else
    admin "CREATE ROLE $role WITH LOGIN PASSWORD '$mot_de_passe'" >/dev/null
  fi
  umask 077
  cat > "$configuration" <<EOF
# Pigment — serveur $serveur. Écrit par scripts/installer.sh ; garder secret.
DATABASE_URL=$DATABASE_URL
ADRESSE_ECOUTE=$ecoute
PIGMENT_SAUVEGARDES=$sauvegardes
RUST_LOG=info
EOF
  umask 022
  etape "Configuration écrite : $configuration"
fi
admin "GRANT SET ON PARAMETER session_replication_role TO $role" >/dev/null
if [ "$(admin "SELECT 1 FROM pg_database WHERE datname = '$base'")" != 1 ]; then
  admin "CREATE DATABASE $base OWNER $role ENCODING 'UTF8' TEMPLATE template0" >/dev/null
  etape "Base créée : $base"
fi

# 3. Binaire et scripts --------------------------------------------------------------------
mkdir -p "$racine/usr/local/bin" "$racine/usr/local/lib/pigment" "$racine$sauvegardes"
install -m 0755 "$binaire" "$racine/usr/local/bin/serveur-$serveur"
install -m 0755 "$ici/sauvegarder.sh" "$ici/restaurer.sh" "$racine/usr/local/lib/pigment/"
chmod 0700 "$racine$sauvegardes"
if [ -n "$portail" ]; then
  # Copié à côté, puis mis à la place : jamais un portail à moitié copié. Lu au démarrage.
  dossier=/usr/local/share/pigment/portail
  mkdir -p "$racine$(dirname "$dossier")"
  rm -rf "$racine$dossier.nouveau"
  cp -R "$portail" "$racine$dossier.nouveau"
  chmod -R a+rX "$racine$dossier.nouveau"
  rm -rf "$racine$dossier"
  mv "$racine$dossier.nouveau" "$racine$dossier"
  grep -q '^PORTAIL_DOSSIER=' "$configuration" || echo "PORTAIL_DOSSIER=$dossier" >> "$configuration"
  etape "Portail web des familles : $dossier"
fi

if [ -n "$telephone" ]; then
  dossier=/usr/local/share/pigment/telephone
  nom=$(basename "$telephone")
  mkdir -p "$racine$dossier"
  # Posée sous son nom une fois entière ; l'ancienne part ensuite. Le serveur suit sans redémarrer.
  install -m 0644 "$telephone" "$racine$dossier/$nom.nouveau"
  mv "$racine$dossier/$nom.nouveau" "$racine$dossier/$nom"
  find "$racine$dossier" -maxdepth 1 -name 'pigment-telephone-*.apk' ! -name "$nom" -delete
  chmod a+rx "$racine/usr/local/share/pigment" "$racine$dossier"
  grep -q '^TELEPHONE_DOSSIER=' "$configuration" || echo "TELEPHONE_DOSSIER=$dossier" >> "$configuration"
  etape "Application des téléphones : $nom"
fi

# 4. Services ------------------------------------------------------------------------------
unites="$racine/etc/systemd/system"
mkdir -p "$unites"
cat > "$unites/pigment-$serveur.service" <<EOF
[Unit]
Description=Pigment — serveur $serveur
After=network-online.target postgresql.service
Requires=postgresql.service

[Service]
EnvironmentFile=/etc/pigment/$serveur.env
ExecStart=/usr/local/bin/serveur-$serveur
Restart=always
RestartSec=5
DynamicUser=yes
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes

[Install]
WantedBy=multi-user.target
EOF
cat > "$unites/pigment-sauvegarde-$serveur.service" <<EOF
[Unit]
Description=Pigment — sauvegarde de la base ($serveur)
After=postgresql.service

[Service]
Type=oneshot
EnvironmentFile=/etc/pigment/$serveur.env
ExecStart=/usr/local/lib/pigment/sauvegarder.sh
EOF
cat > "$unites/pigment-sauvegarde-$serveur.timer" <<EOF
[Unit]
Description=Pigment — sauvegarde quotidienne ($serveur)

[Timer]
OnCalendar=*-*-* 13:30
OnCalendar=*-*-* 19:00
Persistent=true

[Install]
WantedBy=timers.target
EOF

if [ -z "${PIGMENT_SANS_SYSTEMD:-}" ] && command -v systemctl >/dev/null 2>&1; then
  systemctl daemon-reload
  systemctl enable --now "pigment-$serveur.service" "pigment-sauvegarde-$serveur.timer"
  # Mise à jour : le service tournait déjà avec l'ancien programme.
  systemctl restart "pigment-$serveur.service"
  ecoute="${ADRESSE_ECOUTE:-$ecoute}"
  port="${ecoute##*:}"
  repond=
  for _ in $(seq 1 60); do curl -sf -m 5 "http://127.0.0.1:$port/sante" >/dev/null 2>&1 && { repond=1; break; }; sleep 1; done
  [ -n "$repond" ] || { echo "Le serveur ne répond pas : journalctl -u pigment-$serveur" >&2; exit 1; }
  etape "Services actifs : pigment-$serveur, pigment-sauvegarde-$serveur.timer"
else
  etape "Services écrits sans être activés (PIGMENT_SANS_SYSTEMD)"
fi
# 5. Relais HTTPS du cloud -----------------------------------------------------------------
if [ -n "$adresse" ]; then
  if ! command -v caddy >/dev/null 2>&1; then
    etape "Installation du relais HTTPS (Caddy)"
    apt-get install -y -q caddy
  fi
  relais="$racine/etc/caddy"
  mkdir -p "$relais"
  ecoute="${ADRESSE_ECOUTE:-$ecoute}"
  globales=
  case "${PIGMENT_ACME:-}" in
    "") ;;
    maison) globales=$'\tlocal_certs\n' ;;
    *) globales=$'\tacme_ca '"$PIGMENT_ACME"$'\n' ;;
  esac
  cat > "$relais/pigment.nouveau" <<EOF
# Pigment — relais HTTPS du cloud (D-118). Écrit par scripts/installer.sh, qui le réécrit.
# Le certificat se demande et se renouvelle seul ; http:// mène à https://. Le relais dit au cloud
# l'adresse de qui demande, et n'écrit aucun journal des visites.
{
${globales}	grace_period 10s
}

$adresse {
	encode gzip
	header Strict-Transport-Security "max-age=31536000"
	reverse_proxy 127.0.0.1:${ecoute##*:}
}
EOF
  caddy validate --adapter caddyfile --config "$relais/pigment.nouveau" >/dev/null 2>&1 \
    || { echo "Relais HTTPS : configuration refusée par Caddy ($relais/pigment.nouveau)" >&2; exit 1; }
  # Un réglage écrit par quelqu'un d'autre ne s'efface pas : on le met de côté.
  if [ -f "$relais/Caddyfile" ] && ! grep -q '^# Pigment — relais' "$relais/Caddyfile"; then
    mv "$relais/Caddyfile" "$relais/Caddyfile.avant-pigment"
    etape "Ancienne configuration de Caddy gardée : $relais/Caddyfile.avant-pigment"
  fi
  mv "$relais/pigment.nouveau" "$relais/Caddyfile"
  chmod 0644 "$relais/Caddyfile"
  # Le service d'Ubuntu ne relance pas Caddy quand il tombe : le portail resterait fermé jusqu'à ce
  # que quelqu'un s'en aperçoive.
  mkdir -p "$unites/caddy.service.d"
  printf '[Unit]\nStartLimitIntervalSec=0\n\n[Service]\nRestart=always\nRestartSec=2\n' \
    > "$unites/caddy.service.d/pigment.conf"
  if [ -z "${PIGMENT_SANS_SYSTEMD:-}" ] && command -v systemctl >/dev/null 2>&1; then
    # Le pare-feu d'Ubuntu, s'il est en service, laisse passer le portail.
    if command -v ufw >/dev/null 2>&1 && ufw status | grep -q '^Status: active'; then
      ufw allow 80/tcp >/dev/null; ufw allow 443/tcp >/dev/null
    fi
    systemctl daemon-reload
    systemctl enable -q caddy
    # Relancé, et non rechargé : pendant un rechargement, l'ancien et le nouveau réglage se partagent
    # les ports, et une demande peut rester entre les deux. Le cloud vient de redémarrer, lui aussi.
    # Un port encore pris un instant n'arrête pas l'installation : systemd le relance (E-305).
    systemctl restart caddy || true
    repond=
    for _ in $(seq 1 60); do
      curl -sf -m 5 --resolve "$adresse:443:127.0.0.1" "https://$adresse/sante" >/dev/null 2>&1 && { repond=1; break; }
      sleep 1
    done
    if [ -n "$repond" ]; then
      etape "Portail en ligne : https://$adresse"
    elif ! systemctl is-active -q caddy; then
      echo "Le relais HTTPS ne démarre pas. Ce qui tient les ports 80 et 443 :" >&2
      ss -Hltnp '( sport = :80 or sport = :443 )' >&2 || true
      journalctl -u caddy --no-pager -n 3 -o cat >&2 || true
      exit 1
    else
      # Pas un échec : le relais redemande le certificat de lui-même, tant que le nom ne mène pas ici.
      echo "Le certificat de $adresse n'est pas encore là. Vérifier que ce nom mène à cette machine" >&2
      echo "(il mène à : $(getent ahosts "$adresse" | awk '{print $1}' | sort -u | paste -sd' ' || true)) et que" >&2
      echo "les ports 80 et 443 sont ouverts chez l'hébergeur. Il sera redemandé tout seul : journalctl -u caddy" >&2
    fi
  else
    etape "Relais HTTPS écrit sans être lancé : $relais/Caddyfile"
  fi
fi
if [ -n "$application" ]; then
  # apt installe aussi ce dont elle a besoin ; il veut un chemin, pas un nom de paquet.
  if [ -n "$racine" ]; then
    etape "Application laissée de côté (PIGMENT_RACINE)"
  else
    apt-get install -y -q "$(realpath "$application")"
    etape "Application installée : « Pigment » dans le menu"
  fi
fi
if [ "$serveur" = ecole ]; then
  etape "Fini. Suite : ouvrir Pigment sur cet ordinateur et créer l'école."
else
  etape "Fini."
fi
