#!/usr/bin/env bash
# L'application des enseignants telle qu'on l'installera (D-119) : le fichier .apk final, réduit
# et optimisé, posé sur le téléphone Android branché (`adb`), ouvert, puis mené jusqu'à
# l'appareil photo. Le parcours complet est dans scripts/essai-application.sh.
#   scripts/essai-apk.sh <fichier.apk> <dossier des captures>
set -euo pipefail
apk="$1"; captures="$2"
mkdir -p "$captures"
appli=gn.pigment.telephone
ecran() { # Ce que l'écran dit, comme l'entend une personne qui ne voit pas.
  adb shell uiautomator dump /data/local/tmp/ecran.xml >/dev/null 2>&1 || return 0
  adb shell cat /data/local/tmp/ecran.xml
}
voir() {
  for _ in $(seq 1 40); do
    if ecran | grep -q "$1"; then return 0; fi
    sleep 1
  done
  echo "ÉCHEC : « $1 » n'est jamais venu à l'écran"; ecran | head -c 3000; adb exec-out screencap -p > "$captures/echec.png"
  adb logcat -d | grep -iE "flutter|AndroidRuntime|$appli" | tail -60; exit 1
}
toucher() { # Au milieu de ce qui porte ce texte.
  ecran | tr '>' '\n' | grep "$1" | head -1 \
    | sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/' \
    | { read -r a b c d; adb shell input tap $(((a + c) / 2)) $(((b + d) / 2)); }
}
adb uninstall $appli >/dev/null 2>&1 || true
adb install "$apk" >/dev/null
adb shell pm grant $appli android.permission.CAMERA
adb logcat -c
adb shell am start -W -n $appli/.MainActivity | grep -E "Status|TotalTime"
voir "Relier ce téléphone"
adb exec-out screencap -p > "$captures/apk-ouverte.png"
toucher "Scanner l"
voir "au milieu de l"
sleep 3
adb exec-out screencap -p > "$captures/apk-scanner.png"
adb shell pidof $appli >/dev/null || { echo "ÉCHEC : l'application s'est fermée"; adb logcat -d | tail -80; exit 1; }
if adb logcat -d | grep -E "FATAL EXCEPTION|Unhandled Exception"; then exit 1; fi
echo "Application installée, ouverte, appareil photo atteint."
