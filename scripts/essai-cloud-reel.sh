#!/usr/bin/env bash
# Le cloud mis en ligne sur une machine neuve avec systemd (D-118), par la commande qu'on donnera à
# l'hébergeur : certificat demandé à une autorité d'essai (Pebble, celle de Let's Encrypt), HTTPS,
# école inventée reliée par l'adresse publique, pannes, sauvegarde, mise à jour. Lancé par
# .github/workflows/portail.yml ; il installe et casse exprès : jamais sur un vrai cloud.
#   sudo scripts/essai-cloud-reel.sh
# Écrit l'adresse, le papier du parent et l'autorité d'essai dans /tmp/essai-cloud, pour les téléphones.
set -euo pipefail
cd "$(dirname "$0")/.."
adresse=familles.exemple.gn
echecs=0
verifier() { local quoi="$1"; shift; if "$@" >/dev/null 2>&1; then echo "- $quoi"; else echo "ÉCHEC - $quoi"; echecs=$((echecs + 1)); fi; }
non() { ! "$@"; }
sante() { curl -sf -m 5 "https://$adresse/sante" | grep -q ok; }
# Ce que fait la machine quand une installation reste bloquée.
montrer() {
  echo "--- bloqué : ce qui tourne"
  ps -eo pid,etimes,stat,wchan:20,args | grep -E 'curl|caddy|systemctl|installer|en-ligne' | grep -v grep || true
  systemctl list-jobs --no-pager || true
  ss -tanp | grep -E ':(443|80|8080) ' || true
  curl -sv -m 5 "https://$adresse/sante" 2>&1 | tail -15 || true
  journalctl -u caddy -u pigment-cloud --no-pager -n 60 -o cat | cut -c1-300 || true
}
attendre() { local s="$1"; shift; for _ in $(seq 1 "$s"); do "$@" && return 0; sleep 1; done; return 1; }
sql() { psql "$(sed -n 's/^DATABASE_URL=//p' /etc/pigment/cloud.env)" -qtAXc "$1"; }
ip=$(hostname -I | tr ' ' '\n' | grep -m1 '\.')
echange=/tmp/essai-cloud
rm -rf "$echange"; mkdir -p "$echange"

echo "--- le nom mène à cette machine, une autorité d'essai signe"
echo "$ip $adresse" >> /etc/hosts
docker create --name pebble --network host -e PEBBLE_VA_NOSLEEP=1 ghcr.io/letsencrypt/pebble:2.7.0 -config /etc/essai.json >/dev/null
docker cp pebble:/test/certs "$echange/pebble" 
cat > "$echange/pebble.json" <<'EOF'
{"pebble": {"listenAddress": "0.0.0.0:14000", "managementListenAddress": "0.0.0.0:15000",
  "certificate": "test/certs/localhost/cert.pem", "privateKey": "test/certs/localhost/key.pem",
  "httpPort": 80, "tlsPort": 443, "ocspResponderURL": "", "externalAccountBindingRequired": false}}
EOF
docker cp "$echange/pebble.json" pebble:/etc/essai.json
docker start pebble >/dev/null
cp "$echange/pebble/pebble.minica.pem" /usr/local/share/ca-certificates/pebble-porte.crt
update-ca-certificates >/dev/null 2>&1
attendre 30 curl -sf -m 10 -o "$echange/racine.pem" https://localhost:15000/roots/0
cp "$echange/racine.pem" /usr/local/share/ca-certificates/pebble-signe.crt
update-ca-certificates >/dev/null 2>&1

debut=$SECONDS
surveiller() { for _ in $(seq 1 "$1"); do sleep 1; done; montrer; }
surveiller 1140 & garde=$!
PIGMENT_ACME=https://localhost:14000/dir timeout 1200 ./scripts/en-ligne.sh "$adresse" --essai | tee "$echange/en-ligne.log" || { montrer; exit 1; }
kill "$garde" 2>/dev/null || true
echo "Mise en ligne : $((SECONDS - debut)) s"

[ ! -e /dev/vcs1 ] || verifier "le papier du parent se lit sur l'écran de la machine" grep -qaF "$(sed -n 's/^ *Code : *//p' /root/pigment-essai.txt)" /dev/vcs1
verifier "le portail répond en https, avec un certificat reconnu" sante
verifier "il a été signé par l'autorité d'essai" bash -c "echo | openssl s_client -connect $adresse:443 -servername $adresse 2>/dev/null | openssl x509 -noout -issuer | grep -q Pebble"
verifier "http mène à https" test "$(curl -s -m 10 -o /dev/null -w '%{http_code} %{redirect_url}' "http://$adresse/")" = "308 https://$adresse/"
verifier "le programme ne s'atteint pas sans le relais" non curl -s -m 3 "http://$ip:8080/sante"
verifier "la base ne s'atteint pas du dehors" non pg_isready -q -h "$ip"
verifier "la configuration n'est lisible que par l'administrateur" test "$(stat -c '%a %U' /etc/pigment/cloud.env)" = "600 root"
verifier "le papier d'essai aussi" test "$(stat -c '%a %U' /root/pigment-essai.txt)" = "600 root"
verifier "il démarre avec la machine, le relais aussi" systemctl is-enabled pigment-cloud.service caddy.service
verifier "deux sauvegardes par jour" systemctl is-active pigment-sauvegarde-cloud.timer
verifier "aucun code de SMS dans le journal" non grep -q PORTAIL_CODES_JOURNAL /etc/pigment/cloud.env

curl -s -m 10 -o /dev/null -H 'X-Forwarded-For: 9.9.9.9' -H 'Content-Type: application/json' -d '{"identifiant":"622999998","mot_de_passe":"x"}' "https://$adresse/portail/session"
verifier "le cloud voit l'adresse de qui demande, pas celle qu'il prétend" test "$(sql "SELECT reseau FROM tentative_connexion WHERE identifiant = '+224622999998'")" = "$ip"

pkill -9 -x serveur-cloud
verifier "il revient seul après une panne" attendre 30 sante
pkill -9 -x caddy || true
verifier "le relais aussi" attendre 30 sante
systemctl start pigment-sauvegarde-cloud.service
verifier "la sauvegarde écrit un fichier" test -s "$(ls -1t /var/lib/pigment/sauvegardes/*.dump | head -1)"

avant=$(sha256sum /etc/pigment/cloud.env /root/pigment-essai.txt); pid=$(pgrep -x serveur-cloud)
PIGMENT_ACME=https://localhost:14000/dir ./scripts/en-ligne.sh "$adresse" --essai > "$echange/deuxieme.log" 2>&1 || tail -20 "$echange/deuxieme.log"
verifier "la même commande met à jour : configuration et papier gardés" test "$(sha256sum /etc/pigment/cloud.env /root/pigment-essai.txt)" = "$avant"
verifier "elle lance le nouveau programme" test "$(pgrep -x serveur-cloud)" != "$pid"
# Le relais comme au premier jour, puis l'installation : dix fois, et aucune ne reste bloquée (E-290).
for tour in $(seq 1 10); do
  systemctl stop caddy
  rm -rf /var/lib/caddy/.local /var/lib/caddy/.config /etc/systemd/system/caddy.service.d
  printf ':80 {\n\troot * /usr/share/caddy\n\tfile_server\n}\n' > /etc/caddy/Caddyfile
  systemctl daemon-reload; systemctl start caddy
  surveiller 45 & garde=$!
  debut=$SECONDS
  PIGMENT_ACME=https://localhost:14000/dir timeout 60 ./scripts/installer.sh cloud target/release/serveur-cloud portail/dist "$adresse" > "$echange/tour.log" 2>&1 || true
  kill "$garde" 2>/dev/null || true
  grep -q 'Portail en ligne' "$echange/tour.log" || { echo "ÉCHEC - installation $tour ($((SECONDS - debut)) s)"; echecs=$((echecs + 1)); tail -5 "$echange/tour.log"; }
done
verifier "après dix installations de suite, le portail répond" sante
# Un autre programme tient le port 443, le temps que le relais trébuche dessus (E-305).
systemctl stop caddy
depuis=$(date '+%Y-%m-%d %H:%M:%S')
trebuche() { journalctl -u caddy --since "$depuis" -o cat | grep -q 'address already in use'; }
timeout 90 python3 -c "import socket, time; s = socket.socket(socket.AF_INET6); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(('::', 443)); s.listen(); time.sleep(90)" & pris=$!
(attendre 60 trebuche || true; kill "$pris") 2>/dev/null &
PIGMENT_ACME=https://localhost:14000/dir timeout 90 ./scripts/installer.sh cloud target/release/serveur-cloud portail/dist "$adresse" > "$echange/tour.log" 2>&1 || tail -5 "$echange/tour.log"
verifier "le port 443 était pris au démarrage du relais" trebuche
verifier "un port pris un instant n'arrête pas l'installation" grep -q 'Portail en ligne' "$echange/tour.log"
verifier "une seule école inventée" test "$(sql "SELECT count(*) FROM ecole")" = 1

# Pour les téléphones, qui s'essaient sans droits d'administrateur.
sed -n 's/.*Nom de connexion : *//p; s/^ *Code : *//p' /root/pigment-essai.txt > "$echange/papier"
echo "$adresse" > "$echange/adresse"
chmod -R a+rX "$echange"
journalctl -u pigment-cloud --no-pager -n 6
if [ "$echecs" != 0 ]; then journalctl -u caddy --no-pager -n 30; echo "$echecs échec(s)"; exit 1; fi
echo "ESSAI DU CLOUD SUR UNE MACHINE NEUVE : RÉUSSI"
