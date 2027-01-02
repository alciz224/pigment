#!/usr/bin/env bash
# Essai de bout en bout de l'application des enseignants (D-119) : une petite école, un vrai
# serveur d'école, puis l'application Flutter qui se relie, fait l'appel, perd le réseau, le
# retrouve, et se fait retirer par l'école. Ne touche à aucune base du projet.
#   scripts/essai-application.sh [binaire] [dossier-des-captures]
# PIGMENT_ANDROID=oui : sur le téléphone Android branché (`adb`, un téléphone simulé convient)
# au lieu de cette machine. Avec PIGMENT_APK="<version>.apk <suivante>.apk", l'essai est un autre :
# installer l'application depuis la page de l'école, puis la mettre à jour (D-120,
# telephone/essais/installer.mjs). Sans Flutter, l'essai est sauté avec un message.
set -euo pipefail
cd "$(dirname "$0")/.."
binaire="${1:-target/debug/serveur-ecole}"
captures="${2:-}"
if ! command -v flutter >/dev/null; then
  echo "ESSAI DE L'APPLICATION SAUTÉ : Flutter absent."
  exit 0
fi
[ -x "$binaire" ] || cargo build -q -p serveur-ecole
[ -z "$captures" ] || { mkdir -p "$captures"; captures=$(realpath "$captures"); }
base=pigment_essai_application
port=18095
racine=$(mktemp -d)
admin() {
  if [ "$(id -u)" = 0 ]; then su postgres -c "psql -q -v ON_ERROR_STOP=1 -tAc \"$1\""
  else sudo -u postgres psql -q -v ON_ERROR_STOP=1 -tAc "$1"; fi
}
# L'école hors ligne, sur un téléphone simulé : son Wi-Fi n'a pas Internet, les données mobiles en
# ont ; Android préfère donc les données mobiles, d'où le serveur de l'école ne répond pas.
hors_ligne=
regle="OUTPUT ! -o wlan0 -d 10.0.2.2 -p tcp --dport $port -j REJECT"
sondes="captive_portal_http_url captive_portal_https_url captive_portal_fallback_url captive_portal_other_fallback_urls"
par_ou() { adb shell ip route get 10.0.2.2 2>/dev/null | grep -oE 'dev [a-z0-9]+' | head -1 || true; }
wifi_la() { [ -n "$(adb shell ip -o -4 addr show wlan0 2>/dev/null | grep inet)" ]; }
mobile_sert() { # Android a vérifié que les données mobiles ont Internet, et passe par elles.
  local p; p=$(par_ou)
  [ -n "$p" ] && [ "$p" != "dev wlan0" ] && [ -n "$(adb shell dumpsys connectivity | grep -E 'Transports: CELLULAR[^]]*VALIDATED')" ]
}
jusqua() { # jusqua <secondes> <condition> <ce qui manque>
  for _ in $(seq 1 "$1"); do if $2; then return 0; fi; sleep 1; done
  echo "ÉCHEC : $3"
  adb shell "ip -o -4 addr; ip rule; dumpsys connectivity | grep -E 'Active default|NetworkAgentInfo'" | cut -c1-400
  exit 1
}
couper_internet() {
  if [ -z "$(adb shell getprop ro.kernel.qemu)$(adb shell getprop ro.boot.qemu)" ]; then
    echo "Vrai téléphone : ses réglages ne sont pas touchés, l'école hors ligne n'est pas imitée."
    return 0
  fi
  # Le Wi-Fi simulé arrive après le démarrage.
  jusqua 120 wifi_la "pas de Wi-Fi dans ce téléphone simulé"
  adb root >/dev/null; adb wait-for-device
  adb shell svc wifi disable
  # Un essai déjà passé sur ce téléphone les a laissées notées « sans Internet » : rebranchées, elles
  # se vérifient de nouveau.
  for _ in $(seq 1 20); do mobile_sert && break; sleep 1; done
  mobile_sert || adb shell "svc data disable; sleep 3; svc data enable"
  jusqua 90 mobile_sert "pas de données mobiles"
  # Où Android vérifie qu'un réseau a Internet : désormais nulle part. Le Wi-Fi n'en aura donc pas.
  for r in $sondes; do adb shell settings put global "$r" "http://10.0.2.2:9/rien"; done
  adb shell settings put global captive_portal_server 10.0.2.2:9
  hors_ligne=oui
  adb shell svc wifi enable
  jusqua 90 wifi_la "le Wi-Fi n'est pas revenu"
  sleep 10
  jusqua 30 mobile_sert "Android ne préfère pas les données mobiles"
  adb shell iptables -I $regle
  echo "École hors ligne : Wi-Fi sans Internet, Android passe par « $(par_ou) »."
  if timeout 10 adb shell "toybox nc -w 3 10.0.2.2 $port </dev/null" >/dev/null 2>&1; then
    echo "ÉCHEC : le serveur répond par les données mobiles, l'essai ne prouverait rien"; exit 1
  fi
}
nettoyer() {
  # Sans couper le Wi-Fi de nouveau : il se vérifiera à sa prochaine connexion.
  if [ -n "$hors_ligne" ]; then
    timeout 20 adb shell "iptables -D $regle; for r in $sondes captive_portal_server; do settings delete global \$r; done" >/dev/null 2>&1 || true
  fi
  [ -n "${pid:-}" ] && kill "$pid" 2>/dev/null || true
  admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
  rm -rf "$racine"
}
trap 'statut=$?; [ $statut -ne 0 ] && { echo "--- journal du serveur"; tail -20 "$racine/serveur.log" 2>/dev/null || true; }; nettoyer; exit $statut' EXIT
admin "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null
admin "CREATE DATABASE $base OWNER school" >/dev/null
export DATABASE_URL="postgres://school:school@localhost:5432/$base"

echo "--- petite école, et poste de la direction"
PIGMENT_BASE_ESSAI="$DATABASE_URL" cargo test -q -p coeur --test ecole_d_essai -- --ignored l_ecole_des_telephones \
  > "$racine/ecole.log" 2>&1 || { cat "$racine/ecole.log"; exit 1; }
cle=$(echo "rentree2026" | "$binaire" inscrire-poste 622000111 E01 "Poste de la direction" \
  | sed -n 's/.*: \([0-9a-f]\{64\}\)$/\1/p')
[ -n "$cle" ] || { echo "ÉCHEC : pas de clé de poste"; exit 1; }

echo "--- serveur d'école"
mkdir "$racine/donne"
TELEPHONE_DOSSIER="$racine/donne" ADRESSE_ECOUTE=0.0.0.0:$port "$binaire" > "$racine/serveur.log" 2>&1 &
pid=$!
for _ in $(seq 1 50); do
  curl -sf -m 5 --noproxy '*' -o /dev/null "http://127.0.0.1:$port/appareil/ecole" && break
  sleep 0.2
done

if [ -n "${PIGMENT_APK:-}" ]; then
  echo "--- installer depuis l'école, puis mettre à jour, sur le téléphone Android"
  couper_internet
  PIGMENT_ICI=http://127.0.0.1:$port PIGMENT_SERVEUR=10.0.2.2:$port PIGMENT_CLE="$cle" PIGMENT_DONNE="$racine/donne" \
    PIGMENT_CAPTURES="${captures:-$racine/captures}" timeout --kill-after=10 900 node telephone/essais/installer.mjs
  exit
fi

cd telephone
flutter pub get >/dev/null
if [ "${PIGMENT_ANDROID:-}" = oui ]; then
  echo "--- parcours sur le téléphone Android"
  couper_internet
  # 10.0.2.2 : cette machine, vue d'un téléphone simulé.
  # Une fin certaine : une application qui ne démarre pas laisse `flutter test` attendre sans fin.
  essayer_parcours() {
    adb logcat -c
    timeout --kill-after=10 300 flutter test integration_test --no-pub -d "$(adb devices | sed -n 's/\tdevice$//p' | head -1)" \
      --dart-define=PIGMENT_SERVEUR=10.0.2.2:$port --dart-define=PIGMENT_CLE="$cle" 2>&1 | tee "$racine/parcours.log"
  }
  # Une seconde fois si c'est l'outil `adb` qui s'est figé en posant l'application, arrêté avec elle
  # (-15) : rien n'a encore été essayé (E-313). Tout autre échec reste un échec.
  seconde_fois() {
    grep -q "ADB exited with exit code -15" "$racine/parcours.log" || return 1
    echo "    adb figé pendant l'installation : une seconde fois"
    adb kill-server; adb start-server; adb wait-for-device
    essayer_parcours
  }
  essayer_parcours || seconde_fois || {
    echo "ÉCHEC du parcours ; ce que le téléphone en dit :"
    timeout 30 adb logcat -d | grep -iE "flutter|AndroidRuntime|FATAL|gn.pigment|ActivityManager.*pigment| DEBUG " | cut -c1-260 | tail -90
    timeout 20 adb shell "ip -o -4 addr; ip rule" || true
    free -m
    exit 1
  }
else
  echo "--- parcours"
  PIGMENT_CAPTURES="$captures" flutter test essais/parcours_test.dart --no-pub \
    --dart-define=PIGMENT_SERVEUR=127.0.0.1:$port --dart-define=PIGMENT_CLE="$cle"
fi
