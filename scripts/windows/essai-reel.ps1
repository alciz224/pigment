<#
.SYNOPSIS
  L'essai sur un vrai Windows (D-117) : ce que « Installer Pigment.cmd » a laissé sur la machine.
  Lancé par .github/workflows/installation.yml ; il arrête et relance le serveur : jamais dans une école.
#>
[CmdletBinding()]
param([Parameter(Mandatory = $true)] [string] $Kit)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$echecs = @()
function Verifier([string] $quoi, [bool] $bon, [string] $detail = '') {
  if ($bon) { Write-Host "- $quoi" } else { Write-Host "ÉCHEC - $quoi $detail"; $script:echecs += $quoi }
}
function Sante { try { (Invoke-RestMethod 'http://127.0.0.1:8080/sante' -TimeoutSec 3) -eq 'ok' } catch { $false } }
function Attendre([scriptblock] $quoi, [int] $secondes) {
  $fin = (Get-Date).AddSeconds($secondes)
  while ((Get-Date) -lt $fin) { if (& $quoi) { return $true }; Start-Sleep -Milliseconds 700 }
  return $false
}
$donnees = 'C:\ProgramData\Pigment'
$config = Join-Path $donnees 'ecole.env'

# Ce qui est en place ----------------------------------------------------------------------------
Verifier 'le serveur répond' (Sante)
$p = Get-CimInstance Win32_Process -Filter "Name = 'serveur-ecole.exe'" | Select-Object -First 1
$proprietaire = (Invoke-CimMethod -InputObject $p -MethodName GetOwner).User
Verifier 'le serveur tourne sans session ouverte (compte SYSTEM)' ($proprietaire -in 'SYSTEM', 'Système') $proprietaire
Verifier 'la tâche du serveur est en cours' ((Get-ScheduledTask 'Pigment école').State -eq 'Running')
Verifier 'il démarre avec le PC' ((Get-ScheduledTask 'Pigment école').Triggers[0].CimClass.CimClassName -eq 'MSFT_TaskBootTrigger')
Verifier 'deux sauvegardes par jour' ((Get-ScheduledTask 'Pigment sauvegarde').Triggers.Count -eq 2)
$regle = Get-NetFirewallRule -DisplayName 'Pigment école'
Verifier 'le pare-feu laisse passer le réseau de l''école, pas le réseau public' ("$($regle.Profile)" -eq 'Domain, Private') "$($regle.Profile)"
foreach ($f in $config, (Join-Path $donnees 'postgres.env'), (Join-Path $donnees 'sauvegardes')) {
  $qui = (Get-Acl $f).Access | ForEach-Object { $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value } | Sort-Object -Unique
  Verifier "$(Split-Path -Leaf $f) : lisible par l'administrateur seul" (("$qui") -eq 'S-1-5-18 S-1-5-32-544') "$qui"
}
$secret = if ((Get-Content (Join-Path $donnees 'postgres.env') -Raw) -match '//postgres:([A-Za-z0-9]+)@') { $Matches[1] } else { throw 'mot de passe de postgres introuvable' }
$traces = @(Get-ChildItem "$env:LOCALAPPDATA\Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState", $env:TEMP -Recurse -File -Include '*.log', '*.txt' -ErrorAction SilentlyContinue |
  Where-Object { Select-String -Path $_.FullName -SimpleMatch $secret -Quiet -ErrorAction SilentlyContinue })
Verifier 'aucun journal ne garde le mot de passe de PostgreSQL' ($traces.Count -eq 0) (($traces | ForEach-Object { $_.FullName }) -join ', ')
$url = (Get-Content $config -Encoding utf8 | Where-Object { $_ -like 'DATABASE_URL=*' }).Substring('DATABASE_URL='.Length)
$psql = Join-Path ((Get-Content $config -Encoding utf8 | Where-Object { $_ -like 'PIGMENT_PG_BIN=*' }).Substring('PIGMENT_PG_BIN='.Length)) 'psql.exe'
$code = & $psql -w -tAc 'SHOW server_encoding' $url
Verifier 'la base garde tous les accents (UTF-8)' ("$code".Trim() -eq 'UTF8') "$code"
$ip = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' } | Select-Object -First 1).IPAddress
$dit = & curl.exe -s -X POST -H "X-Heure-Appareil: $((Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))" -d '{}' "http://${ip}:8080/bureau/installation"
Verifier 'par le réseau, la première installation est refusée' ("$dit" -like '*SUR_LE_SERVEUR_SEULEMENT*') "$dit"

# Une panne, puis PostgreSQL arrêté : le serveur revient seul --------------------------------------
Get-Process serveur-ecole | Stop-Process -Force
Verifier 'arrêté net, le serveur est bien arrêté' (-not (Sante))
Verifier 'il revient seul après une panne' (Attendre { Sante } 60)
Verifier 'la raison de l''arrêt est gardée' ((Get-Content "$donnees\journaux\dernier-arret.log" -Raw -Encoding utf8 -ErrorAction SilentlyContinue) -like '*arrêté (code *')
$faux = Join-Path $env:TEMP 'pigment-essai'; New-Item -ItemType Directory -Force $faux | Out-Null
Set-Content "$faux\ecole.env" 'mauvaise ligne'
$l = Start-Process powershell.exe -PassThru -WindowStyle Hidden -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"C:\Program Files\Pigment\lancer.ps1`" -Binaire `"C:\Program Files\Pigment\serveur-ecole.exe`" -Config `"$faux\ecole.env`""
$lu = Attendre { (Get-Content "$faux\dernier-arret.log" -Raw -Encoding utf8 -ErrorAction SilentlyContinue) -like '*« NOM=valeur » attendu*' } 20
Stop-Process -Id $l.Id -Force
Verifier 'une configuration abîmée se dit, accents compris' $lu "$(Get-Content "$faux\dernier-arret.log" -Encoding utf8 -ErrorAction SilentlyContinue)"
$service = Get-Service 'postgresql*' | Select-Object -First 1
Verifier 'PostgreSQL démarre avec le PC' ($service.StartType -eq 'Automatic')
Stop-ScheduledTask 'Pigment école'; Get-Process serveur-ecole -ErrorAction SilentlyContinue | Stop-Process -Force
Stop-Service $service.Name -Force
Start-ScheduledTask 'Pigment école'; Start-Sleep -Seconds 8
Start-Service $service.Name
Verifier 'PostgreSQL prêt après lui, comme au démarrage du PC : il l''attend' (Attendre { Sante } 90)

# Sauvegarde par la tâche, puis restauration --------------------------------------------------------
Start-ScheduledTask 'Pigment sauvegarde'
$fait = Attendre { (Get-ScheduledTask 'Pigment sauvegarde').State -eq 'Ready' -and (Get-ChildItem "$donnees\sauvegardes\*.dump") } 60
Verifier 'la tâche de sauvegarde écrit un fichier' $fait
$dump = Get-ChildItem "$donnees\sauvegardes\*.dump" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$sortie = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File 'C:\Program Files\Pigment\restaurer.ps1' -Config $config -Fichier $dump.FullName -Base pigment_ecole_2 2>&1
Verifier 'elle se restaure, sans mot de passe à retrouver' ($LASTEXITCODE -eq 0 -and "$sortie" -like '*Restaurée : pigment_ecole_2*') "$sortie"

# Relancer l'installation, comme pour une mise à jour --------------------------------------------------
# Cette fois, avec l'application des enseignants à côté de l'installateur (D-120).
function Reglages { (Get-Content $config -Encoding utf8 | Where-Object { $_ -notlike 'TELEPHONE_DOSSIER=*' }) -join "`n" }
$avant = Reglages
if (-not (Get-ChildItem $Kit -Filter 'pigment-telephone-*.apk')) {
  [IO.File]::WriteAllText((Join-Path $Kit 'pigment-telephone-7.apk'), 'pour essai')
}
$telephone = Get-ChildItem $Kit -Filter 'pigment-telephone-*.apk' | Select-Object -First 1
Copy-Item 'C:\Program Files\Pigment\serveur-ecole.exe' "$env:TEMP\avant.exe" -Force
$env:PIGMENT_SANS_PAUSE = '1'
& cmd.exe /c "`"$Kit\Installer Pigment.cmd`" -SansOuvrir"
Verifier 'relancée pendant que le serveur tourne, l''installation réussit' ($LASTEXITCODE -eq 0)
Verifier 'la configuration n''a pas changé' ((Reglages) -ceq $avant)
Verifier 'le serveur répond de nouveau' (Attendre { Sante } 60)
& curl.exe -s -o "$env:TEMP\recue.apk" "http://${ip}:8080/telephone/pigment.apk"
Verifier 'par le réseau, il donne l''application aux téléphones' ((Get-FileHash "$env:TEMP\recue.apk").Hash -eq (Get-FileHash $telephone.FullName).Hash)
Verifier 'sa page dit comment l''installer' ("$(& curl.exe -s "http://${ip}:8080/telephone")" -like '*/telephone/pigment.apk*')

Write-Host ''
Write-Host '--- fin du journal du serveur'
Get-Content "$donnees\journaux\ecole.log" -Encoding utf8 -Tail 12
if ($echecs.Count) { throw "$($echecs.Count) échec(s) : $($echecs -join ' ; ')" }
Write-Host 'ESSAI SUR UN VRAI WINDOWS : INSTALLATION RÉUSSIE'
