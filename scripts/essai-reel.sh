#!/usr/bin/env bash
# L'essai sur un vrai Linux avec systemd (D-117), le pendant de scripts/windows/essai-reel.ps1 :
# l'installateur, l'école créée, une panne, la sauvegarde, la mise à jour. Lancé par
# .github/workflows/installation.yml ; il installe et casse exprès : jamais dans une école.
#   sudo scripts/essai-reel.sh <serveur-ecole> <Pigment_….deb> [pigment-telephone-….apk]
set -euo pipefail
cd "$(dirname "$0")/.."
binaire="$1"; application="$2"; telephone="${3:-}"
echecs=0
verifier() { local quoi="$1"; shift; if "$@" >/dev/null 2>&1; then echo "- $quoi"; else echo "ÉCHEC - $quoi"; echecs=$((echecs + 1)); fi; }
sante() { curl -sf -m 10 http://127.0.0.1:8080/sante | grep -q ok; }
attendre() { local s="$1"; shift; for _ in $(seq 1 "$s"); do "$@" && return 0; sleep 1; done; return 1; }
appel() { curl -s -m 10 -X POST -H "X-Heure-Appareil: $(date -u +%Y-%m-%dT%H:%M:%SZ)" -d "$2" "http://$1:8080/bureau/installation$3"; }
env=/etc/pigment/ecole.env

./scripts/installer.sh ecole "$binaire" "$application"
verifier "le serveur répond" sante
verifier "il démarre avec la machine" systemctl is-enabled pigment-ecole.service
verifier "deux sauvegardes par jour" systemctl is-active pigment-sauvegarde-ecole.timer
verifier "la configuration n'est lisible que par l'administrateur" test "$(stat -c '%a %U' $env)" = "600 root"
verifier "l'application est installée" test -x /usr/bin/Pigment
verifier "elle est dans le menu" bash -c "grep -l '^Exec=Pigment' /usr/share/applications/*.desktop"

ip=$(hostname -I | tr ' ' '\n' | grep -m1 '\.')
verifier "par le réseau, la première installation est refusée" grep -q SUR_LE_SERVEUR_SEULEMENT <(appel "$ip" '{}' '')
cree=$(appel 127.0.0.1 '{"nom_ecole":"École Kaloum","statut_juridique":"prive","type_enseignement":"general","cycles":["PRIMAIRE"],"directeur_nom":"Bah","directeur_prenom":"Mamadou","directeur_identifiant":"622000111","directeur_mot_de_passe":"rentree2026"}' /creer)
verifier "l'école se crée depuis cet ordinateur" grep -q "est créée" <<< "$cree"
verifier "elle ne se crée pas deux fois" grep -q '"installe"' <(appel 127.0.0.1 '{}' '')

pkill -9 -x serveur-ecole
verifier "il revient seul après une panne" attendre 30 sante
systemctl start pigment-sauvegarde-ecole.service
dump=$(ls -1t /var/lib/pigment/sauvegardes/*.dump | head -1)
verifier "la sauvegarde écrit un fichier" test -s "$dump"

# La mise à jour, cette fois avec l'application des enseignants (D-120).
reglages() { grep -v '^TELEPHONE_DOSSIER=' "$env"; }
if [ -z "$telephone" ]; then telephone=$(mktemp -d)/pigment-telephone-7.apk; echo "pour essai" > "$telephone"; fi
avant=$(reglages); pid=$(pgrep -x serveur-ecole)
./scripts/installer.sh ecole "$binaire" "$application" "$telephone" > /dev/null
verifier "la mise à jour garde la configuration" test "$(reglages)" = "$avant"
verifier "elle lance le nouveau programme" test "$(pgrep -x serveur-ecole)" != "$pid"
verifier "par le réseau, il donne l'application aux téléphones" cmp "$telephone" <(curl -sf -m 30 "http://$ip:8080/telephone/pigment.apk")
verifier "sa page dit comment l'installer" grep -q '/telephone/pigment.apk' <(curl -sf -m 10 "http://$ip:8080/telephone")
verifier "l'école est toujours là" grep -q '"installe"' <(appel 127.0.0.1 '{}' '')

journalctl -u pigment-ecole --no-pager -n 8
[ "$echecs" = 0 ] || { echo "$echecs échec(s)"; exit 1; }
echo "ESSAI SUR UN VRAI LINUX : INSTALLATION RÉUSSIE"
