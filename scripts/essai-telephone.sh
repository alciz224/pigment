#!/usr/bin/env bash
# Le portail sur un téléphone Android simulé (D-118), après scripts/essai-cloud-reel.sh. Le
# téléphone est branché (`adb`) ; on lui fait connaître l'autorité d'essai, comme un téléphone
# connaît déjà les vraies, puis portail/essais/telephone.mjs s'y promène.
#   scripts/essai-telephone.sh <dossier des captures>
set -euo pipefail
cd "$(dirname "$0")/.."
echange=/tmp/essai-cloud
captures="$(mkdir -p "$1" && realpath "$1")"
adb wait-for-device
adb root >/dev/null; sleep 3; adb wait-for-device
empreinte=$(openssl x509 -subject_hash_old -noout -in "$echange/racine.pem")
autorites=/data/misc/user/0/cacerts-added
adb shell "mkdir -p $autorites"
adb push "$echange/racine.pem" "$autorites/$empreinte.0" >/dev/null
adb shell "chown -R system:system $autorites && chmod 755 $autorites && chmod 644 $autorites/$empreinte.0 && restorecon -R $autorites"
# Chrome sans ses questions de premier lancement, comme sur un téléphone déjà servi.
adb shell "echo 'chrome --disable-fre --no-default-browser-check --no-first-run' > /data/local/tmp/chrome-command-line"
adb shell am set-debug-app --persistent com.android.chrome
adb shell settings put secure show_ime_with_hard_keyboard 1
# Une machine lente fait dire à Android qu'une de ses applications ne répond pas, par-dessus Chrome.
adb shell settings put global hide_error_dialogs 1
adb shell pm grant com.android.chrome android.permission.POST_NOTIFICATIONS || true
PIGMENT_URL="https://$(cat "$echange/adresse")" PIGMENT_PAPIER="$(paste -sd' ' "$echange/papier")" PIGMENT_CAPTURES="$captures" \
  timeout 900 node portail/essais/telephone.mjs
