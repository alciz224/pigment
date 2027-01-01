<#
.SYNOPSIS
  Installe le serveur Pigment d'une école sur un PC Windows 10 ou 11 (D-053, D-054).

.DESCRIPTION
  Lancé par « Installer Pigment.cmd » (un double-clic, D-117). À la main, dans PowerShell « en
  tant qu'administrateur » :

    powershell -ExecutionPolicy Bypass -File installer.ps1

  Fait, sans rien écraser de ce qui existe (relançable, aussi pour une mise à jour) :
    0. PostgreSQL 16 s'il manque : l'installateur officiel posé à côté de ce script (clé USB, sans
       Internet), sinon téléchargé par winget. Son mot de passe est tiré au hasard et gardé dans
       C:\ProgramData\Pigment\postgres.env ; s'il était déjà installé, il est demandé ;
    1. le rôle `pigment` (mot de passe tiré au hasard), son droit de mode réplique
       (réception d'une synchronisation, D-024 point 4) et la base `pigment_ecole` ;
    2. le binaire dans C:\Program Files\Pigment, la configuration dans
       C:\ProgramData\Pigment\ecole.env (lisible par SYSTEM et les administrateurs seuls) ; et
       l'application des enseignants, si elle est posée à côté de ce script
       (pigment-telephone-….apk) : le serveur la donnera à leurs téléphones (D-120) ;
    3. la tâche « Pigment école » : démarre avec le PC, sans session ouverte, redémarre après
       une panne ; la tâche « Pigment sauvegarde » (13 h 30 et 19 h) ;
    4. le pare-feu ouvert sur le port du serveur, pour le réseau de l'école (privé) ;
    5. le PC ne se met plus en veille sur secteur (sinon les téléphones perdent le serveur).

  -Racine et -SansWindows servent à l'essai sur une autre machine (dossier vide, sans tâches,
  pare-feu ni veille) : scripts/windows/essai-windows.sh.
#>
[CmdletBinding()]
param(
  # Vide : serveur-ecole.exe, à côté de ce script.
  [string] $Binaire = '',
  [ValidateSet('ecole')] [string] $Serveur = 'ecole',
  # Le dossier bin de PostgreSQL ; vide : cherché dans C:\Program Files\PostgreSQL\<version>\bin.
  [string] $PgBin = '',
  # Adresse d'administration (superutilisateur) ; vide : le mot de passe de « postgres » est demandé.
  [string] $AdminUrl = '',
  [string] $Base = 'pigment_ecole',
  [string] $Ecoute = '0.0.0.0:8080',
  [string] $Racine = '',
  # Où est l'application des enseignants ; vide : à côté de ce script.
  [string] $DossierTelephone = '',
  [switch] $SansWindows,
  # Où écrire ce qui s'est passé, pour qui a lancé l'installation sans voir cette fenêtre.
  [string] $Journal = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Etape([string] $m) { Write-Host "==> $m" }
function Chemin([string] $windows) {
  if ($Racine) { return Join-Path $Racine ($windows -replace '^[A-Za-z]:\\', '' -replace '\\', '/') }
  return $windows
}

if ($Journal) { Start-Transcript -Path $Journal -Force | Out-Null }
# Ici, pas dans param() : Windows PowerShell 5.1 n'y connaît pas encore $PSScriptRoot (E-306).
if (-not $Binaire) { $Binaire = Join-Path $PSScriptRoot 'serveur-ecole.exe' }
if (-not $DossierTelephone) { $DossierTelephone = $PSScriptRoot }
if (-not (Test-Path $Binaire)) { throw "Binaire introuvable : $Binaire" }
if (-not $SansWindows) {
  $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $admin) { throw 'Lancer PowerShell « en tant qu''administrateur ».' }
}

# Un mot de passe que personne n'a à retenir.
function Hasard([int] $longueur) {
  $octets = New-Object byte[] (2 * $longueur)
  [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($octets)
  return ([Convert]::ToBase64String($octets) -replace '[^A-Za-z0-9]', '').Substring(0, $longueur)
}
# Lisible par SYSTEM et les administrateurs seuls.
function Reserver([string] $chemin, [string] $heritage = '') {
  if ($SansWindows) { return }
  & icacls $chemin /inheritance:r /grant:r "*S-1-5-18:${heritage}F" "*S-1-5-32-544:${heritage}F" | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "Droits refusés sur $chemin" }
}
$donnees = Chemin 'C:\ProgramData\Pigment'
$fichierAdmin = Join-Path $donnees 'postgres.env'
New-Item -ItemType Directory -Force -Path $donnees | Out-Null
function LireAdmin {
  if (-not (Test-Path $fichierAdmin)) { return '' }
  $ligne = Get-Content -Path $fichierAdmin -Encoding utf8 | Where-Object { $_ -like 'ADMIN_URL=*' } | Select-Object -First 1
  if ($ligne) { return $ligne.Substring('ADMIN_URL='.Length).Trim() }
  return ''
}

# PostgreSQL --------------------------------------------------------------------------------
function ChercherPostgres {
  Get-ChildItem 'C:\Program Files\PostgreSQL' -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+$' -and [int]$_.Name -ge 16 -and (Test-Path (Join-Path $_.FullName 'bin\psql.exe')) } |
    Sort-Object { [int]$_.Name } -Descending | Select-Object -First 1
}
if (-not $PgBin) {
  $trouve = ChercherPostgres
  if (-not $trouve) {
    # Écrit avant d'installer, et repris si l'installation s'est arrêtée en route : PostgreSQL
    # garderait le premier.
    $secretPostgres = if ((LireAdmin) -match '^postgres://postgres:([A-Za-z0-9]+)@') { $Matches[1] } else { Hasard 24 }
    New-Item -ItemType File -Force -Path $fichierAdmin | Out-Null
    Reserver $fichierAdmin
    Set-Content -Path $fichierAdmin -Encoding utf8 -Value @(
      '# Administrateur de PostgreSQL, tiré au hasard par installer.ps1 ; garder secret.',
      "ADMIN_URL=postgres://postgres:$secretPostgres@localhost:5432/postgres")
    $options = "--mode unattended --unattendedmodeui none --superpassword $secretPostgres --servicepassword $secretPostgres --serverport 5432 --disable-components pgAdmin,stackbuilder"
    $pose = Get-ChildItem $PSScriptRoot -Filter 'postgresql-*-windows-x64.exe' | Sort-Object Name -Descending | Select-Object -First 1
    if ($pose) {
      Etape "PostgreSQL s'installe depuis $($pose.Name) : quelques minutes."
      $p = Start-Process -FilePath $pose.FullName -ArgumentList $options -Wait -PassThru
      if ($p.ExitCode -ne 0) { throw "L'installation de PostgreSQL a échoué (code $($p.ExitCode))." }
    } elseif (Get-Command winget -ErrorAction SilentlyContinue) {
      Etape 'PostgreSQL se télécharge (environ 400 Mo) puis s''installe : laisser cette fenêtre ouverte.'
      & winget install --id PostgreSQL.PostgreSQL.16 --exact --source winget --silent --disable-interactivity `
        --accept-package-agreements --accept-source-agreements --override $options
      $code = $LASTEXITCODE
      # winget note ses commandes entières, donc ce mot de passe, dans son journal (E-276).
      Get-ChildItem "$env:LOCALAPPDATA\Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState\DiagOutputDir", $env:TEMP -Filter '*.log' -File -ErrorAction SilentlyContinue |
        Where-Object { Select-String -Path $_.FullName -SimpleMatch $secretPostgres -Quiet -ErrorAction SilentlyContinue } |
        Remove-Item -Force -ErrorAction SilentlyContinue
      if ($code -ne 0) { throw 'PostgreSQL ne s''est pas installé. Vérifier Internet, ou poser son installateur (postgresql.org, version 16 pour Windows) à côté de ce programme, puis relancer.' }
    } else {
      throw 'PostgreSQL 16 manque. Poser son installateur (postgresql.org, version 16 pour Windows) à côté de ce programme, puis relancer.'
    }
    $trouve = ChercherPostgres
    if (-not $trouve) { throw 'PostgreSQL s''est installé, mais il est introuvable dans C:\Program Files\PostgreSQL.' }
    Etape "PostgreSQL $($trouve.Name) installé."
  }
  $PgBin = Join-Path $trouve.FullName 'bin'
}
# PowerShell 5.1 (Windows) ne connaît pas $IsWindows ; 7 le connaît partout.
$exe = if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) { '' } else { '.exe' }
$psql = Join-Path $PgBin "psql$exe"
if (-not (Test-Path $psql)) { throw "psql introuvable dans $PgBin" }

if (-not $AdminUrl) { $AdminUrl = LireAdmin }
if (-not $AdminUrl) {
  $secret = Read-Host 'Mot de passe de l''utilisateur « postgres » (choisi à l''installation de PostgreSQL)' -AsSecureString
  $clair = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret))
  $AdminUrl = 'postgres://postgres:' + [uri]::EscapeDataString($clair) + '@localhost:5432/postgres'
}
function Admin([string] $sql) {
  # Les options d'abord : après l'adresse, PostgreSQL 16 sous Windows ne les lit pas (E-274). Et
  # jamais de question (`-w`) : personne ne la verrait.
  $r = & $psql -w -v ON_ERROR_STOP=1 -tAc $sql $AdminUrl
  if ($LASTEXITCODE -ne 0) { throw "PostgreSQL a refusé : $($sql -replace "PASSWORD '[^']*'", "PASSWORD '…'")" }
  return "$r".Trim()
}
try { $version = [int](Admin 'SHOW server_version_num') / 10000 } catch {
  throw 'PostgreSQL ne répond pas, ou le mot de passe de « postgres » n''est pas le bon. Relancer pour le redonner.'
}
if ($version -lt 16) { throw "PostgreSQL $version : il faut la version 16 au moins." }

# Rôle, droit, base, configuration --------------------------------------------------------
$configuration = Join-Path $donnees "$Serveur.env"
$journaux = Join-Path $donnees 'journaux'
$sauvegardes = Join-Path $donnees 'sauvegardes'
New-Item -ItemType Directory -Force -Path $journaux, $sauvegardes | Out-Null
if (Test-Path $configuration) {
  Etape "Configuration existante gardée : $configuration"
} else {
  $motDePasse = Hasard 24
  if ((Admin "SELECT count(*) FROM pg_roles WHERE rolname = 'pigment'") -eq '1') {
    Admin "ALTER ROLE pigment WITH LOGIN PASSWORD '$motDePasse'" | Out-Null
  } else {
    Admin "CREATE ROLE pigment WITH LOGIN PASSWORD '$motDePasse'" | Out-Null
  }
  # Les chemins Windows de la configuration ; ceux de l'essai sous -Racine.
  @(
    "# Pigment — serveur $Serveur. Écrit par installer.ps1 ; garder secret.",
    "DATABASE_URL=postgres://pigment:$motDePasse@localhost:5432/$Base",
    "ADRESSE_ECOUTE=$Ecoute",
    "JOURNAL_FICHIER=$(Join-Path $journaux "$Serveur.log")",
    "PIGMENT_SAUVEGARDES=$sauvegardes",
    "PIGMENT_PG_BIN=$PgBin",
    'RUST_LOG=info'
  ) | Set-Content -Path "$configuration.neuf" -Encoding utf8
  Reserver "$configuration.neuf"
  # D'un coup : arrêtée au milieu, l'installation reprendrait une configuration incomplète.
  Move-Item -Force "$configuration.neuf" $configuration
  Reserver $sauvegardes '(OI)(CI)'
  Etape "Configuration écrite : $configuration"
}
Admin 'GRANT SET ON PARAMETER session_replication_role TO pigment' | Out-Null
if ((Admin "SELECT count(*) FROM pg_database WHERE datname = '$Base'") -ne '1') {
  Admin "CREATE DATABASE $Base OWNER pigment ENCODING 'UTF8' TEMPLATE template0" | Out-Null
  Etape "Base créée : $Base"
}

# Binaire et scripts ------------------------------------------------------------------------
$programme = Chemin 'C:\Program Files\Pigment'
New-Item -ItemType Directory -Force -Path $programme | Out-Null
$cible = Join-Path $programme "serveur-$Serveur$exe"
if (-not $SansWindows) {
  # Mise à jour : Windows ne remplace pas un programme qui tourne.
  Get-ScheduledTask -TaskName 'Pigment école' -ErrorAction SilentlyContinue | Stop-ScheduledTask
  Get-Process -Name "serveur-$Serveur" -ErrorAction SilentlyContinue | Stop-Process -Force
  Start-Sleep -Seconds 1
}
Copy-Item -Force $Binaire $cible
Copy-Item -Force (Join-Path $PSScriptRoot 'sauvegarder.ps1'), (Join-Path $PSScriptRoot 'restaurer.ps1'), (Join-Path $PSScriptRoot 'lancer.ps1') $programme

$telephone = Get-ChildItem $DossierTelephone -Filter 'pigment-telephone-*.apk' -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match '^pigment-telephone-\d+\.apk$' } |
  Sort-Object { [int] ($_.BaseName -replace '\D', '') } -Descending | Select-Object -First 1
if ($telephone) {
  $la = Join-Path $programme 'telephone'
  New-Item -ItemType Directory -Force -Path $la | Out-Null
  # Posée sous son nom une fois entière ; l'ancienne part ensuite.
  Copy-Item -Force $telephone.FullName (Join-Path $la "$($telephone.Name).nouveau")
  Move-Item -Force (Join-Path $la "$($telephone.Name).nouveau") (Join-Path $la $telephone.Name)
  Get-ChildItem $la -Filter 'pigment-telephone-*.apk' | Where-Object { $_.Name -ne $telephone.Name } | Remove-Item -Force
  if (-not (Select-String -Path $configuration -Pattern '^TELEPHONE_DOSSIER=' -Quiet)) {
    Add-Content -Path $configuration -Encoding utf8 -Value "TELEPHONE_DOSSIER=$la"
  }
  Etape "Application des téléphones : $($telephone.Name)"
}

if ($SansWindows) {
  Etape 'Tâches, pare-feu et veille laissés de côté (-SansWindows).'
  Etape 'Fini.'
  return
}

# Tâches planifiées ------------------------------------------------------------------------
$systeme = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest
$reglages = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
  -StartWhenAvailable -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1) `
  -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
# Le lanceur relance le serveur s'il s'arrête (PostgreSQL pas encore prêt au démarrage du PC,
# panne) : le « redémarrer en cas d'échec » des tâches ne voit pas un programme qui s'arrête.
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -WorkingDirectory $donnees `
  -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $programme 'lancer.ps1')`" -Binaire `"$cible`" -Config `"$configuration`""
Register-ScheduledTask -TaskName 'Pigment école' -Action $action -Principal $systeme -Settings $reglages `
  -Trigger (New-ScheduledTaskTrigger -AtStartup) -Force | Out-Null
$sauvegarde = New-ScheduledTaskAction -Execute 'powershell.exe' `
  -Argument "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $programme 'sauvegarder.ps1')`" -Config `"$configuration`""
Register-ScheduledTask -TaskName 'Pigment sauvegarde' -Action $sauvegarde -Principal $systeme `
  -Settings (New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries) `
  -Trigger @((New-ScheduledTaskTrigger -Daily -At '13:30'), (New-ScheduledTaskTrigger -Daily -At '19:00')) -Force | Out-Null
Start-ScheduledTask -TaskName 'Pigment école'
Etape 'Tâches « Pigment école » et « Pigment sauvegarde » en place ; le serveur démarre.'

# Pare-feu et veille ----------------------------------------------------------------------
$port = ($Ecoute -split ':')[-1]
if (-not (Get-NetFirewallRule -DisplayName 'Pigment école' -ErrorAction SilentlyContinue)) {
  New-NetFirewallRule -DisplayName 'Pigment école' -Direction Inbound -Protocol TCP -LocalPort $port `
    -Profile Private, Domain -Action Allow | Out-Null
}
Etape "Pare-feu : port $port ouvert sur le réseau privé (le Wi-Fi de l'école doit être « privé »)."
& powercfg /change standby-timeout-ac 0
& powercfg /change hibernate-timeout-ac 0
Etape 'Veille désactivée sur secteur.'

# La première fois, le serveur prépare sa base : quelques secondes, plus sur un PC lent.
$repond = $false
for ($essai = 0; $essai -lt 60 -and -not $repond; $essai++) {
  try { $repond = (Invoke-RestMethod -Uri "http://127.0.0.1:$port/sante" -TimeoutSec 5) -eq 'ok' } catch { Start-Sleep -Seconds 2 }
}
if (-not $repond) {
  foreach ($j in "$Serveur.log", 'dernier-arret.log') {
    $chemin = Join-Path $journaux $j
    if (Test-Path $chemin) { Write-Host "--- $chemin"; Get-Content -Path $chemin -Encoding utf8 -Tail 15 | Write-Host } else { Write-Host "--- $chemin : absent" }
  }
  throw "Le serveur ne répond pas : voir $journaux"
}
Etape 'Le serveur répond.'
Etape 'Fini. Suite : ouvrir Pigment sur cet ordinateur et créer l''école.'
