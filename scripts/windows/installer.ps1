<#
.SYNOPSIS
  Installe le serveur Pigment d'une école sur un PC Windows 10 ou 11 (D-053, D-054).

.DESCRIPTION
  À lancer dans PowerShell « en tant qu'administrateur », PostgreSQL 16 déjà installé
  (installateur officiel, ou : winget install PostgreSQL.PostgreSQL.16) :

    powershell -ExecutionPolicy Bypass -File installer.ps1 -Binaire .\serveur-ecole.exe

  Fait, sans rien écraser de ce qui existe (relançable) :
    1. le rôle `pigment` (mot de passe tiré au hasard), son droit de mode réplique
       (réception d'une synchronisation, D-024 point 4) et la base `pigment_ecole` ;
    2. le binaire dans C:\Program Files\Pigment, la configuration dans
       C:\ProgramData\Pigment\ecole.env (lisible par SYSTEM et les administrateurs seuls) ;
    3. la tâche « Pigment école » : démarre avec le PC, sans session ouverte, redémarre après
       une panne ; la tâche « Pigment sauvegarde » (13 h 30 et 19 h) ;
    4. le pare-feu ouvert sur le port du serveur, pour le réseau de l'école (privé) ;
    5. le PC ne se met plus en veille sur secteur (sinon les téléphones perdent le serveur).

  -Racine et -SansWindows servent à l'essai sur une autre machine (dossier vide, sans tâches,
  pare-feu ni veille) : scripts/windows/essai-windows.sh.
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)] [string] $Binaire,
  [ValidateSet('ecole')] [string] $Serveur = 'ecole',
  # Le dossier bin de PostgreSQL ; vide : cherché dans C:\Program Files\PostgreSQL\<version>\bin.
  [string] $PgBin = '',
  # Adresse d'administration (superutilisateur) ; vide : le mot de passe de « postgres » est demandé.
  [string] $AdminUrl = '',
  [string] $Base = 'pigment_ecole',
  [string] $Ecoute = '0.0.0.0:8080',
  [string] $Racine = '',
  [switch] $SansWindows
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Etape([string] $m) { Write-Host "==> $m" }
function Chemin([string] $windows) {
  if ($Racine) { return Join-Path $Racine ($windows -replace '^[A-Za-z]:\\', '' -replace '\\', '/') }
  return $windows
}

if (-not (Test-Path $Binaire)) { throw "Binaire introuvable : $Binaire" }
if (-not $SansWindows) {
  $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $admin) { throw 'Lancer PowerShell « en tant qu''administrateur ».' }
}

# PostgreSQL --------------------------------------------------------------------------------
if (-not $PgBin) {
  $trouve = Get-ChildItem 'C:\Program Files\PostgreSQL' -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+$' -and [int]$_.Name -ge 16 } |
    Sort-Object { [int]$_.Name } -Descending | Select-Object -First 1
  if (-not $trouve) {
    throw 'PostgreSQL 16 introuvable. L''installer d''abord : winget install PostgreSQL.PostgreSQL.16 (ou l''installateur de postgresql.org), puis relancer.'
  }
  $PgBin = Join-Path $trouve.FullName 'bin'
}
# PowerShell 5.1 (Windows) ne connaît pas $IsWindows ; 7 le connaît partout.
$exe = if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) { '' } else { '.exe' }
$psql = Join-Path $PgBin "psql$exe"
if (-not (Test-Path $psql)) { throw "psql introuvable dans $PgBin" }

if (-not $AdminUrl) {
  $secret = Read-Host 'Mot de passe de l''utilisateur « postgres » (choisi à l''installation de PostgreSQL)' -AsSecureString
  $clair = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret))
  $AdminUrl = 'postgres://postgres:' + [uri]::EscapeDataString($clair) + '@localhost:5432/postgres'
}
function Admin([string] $sql) {
  $r = & $psql $AdminUrl -v ON_ERROR_STOP=1 -tAc $sql
  if ($LASTEXITCODE -ne 0) { throw "PostgreSQL a refusé : $sql" }
  return "$r".Trim()
}
$version = [int](Admin 'SHOW server_version_num') / 10000
if ($version -lt 16) { throw "PostgreSQL $version : il faut la version 16 au moins." }

# Rôle, droit, base, configuration --------------------------------------------------------
$donnees = Chemin 'C:\ProgramData\Pigment'
$configuration = Join-Path $donnees "$Serveur.env"
$journaux = Join-Path $donnees 'journaux'
$sauvegardes = Join-Path $donnees 'sauvegardes'
New-Item -ItemType Directory -Force -Path $donnees, $journaux, $sauvegardes | Out-Null
if (Test-Path $configuration) {
  Etape "Configuration existante gardée : $configuration"
} else {
  $octets = New-Object byte[] 24
  [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($octets)
  $motDePasse = ([Convert]::ToBase64String($octets) -replace '[^A-Za-z0-9]', '').Substring(0, 24)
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
  ) | Set-Content -Path $configuration -Encoding utf8
  if (-not $SansWindows) {
    & icacls $configuration /inheritance:r /grant:r 'SYSTEM:F' '*S-1-5-32-544:F' | Out-Null
    & icacls $sauvegardes /inheritance:r /grant:r 'SYSTEM:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' | Out-Null
  }
  Etape "Configuration écrite : $configuration"
}
Admin 'GRANT SET ON PARAMETER session_replication_role TO pigment' | Out-Null
if ((Admin "SELECT count(*) FROM pg_database WHERE datname = '$Base'") -ne '1') {
  Admin "CREATE DATABASE $Base OWNER pigment" | Out-Null
  Etape "Base créée : $Base"
}

# Binaire et scripts ------------------------------------------------------------------------
$programme = Chemin 'C:\Program Files\Pigment'
New-Item -ItemType Directory -Force -Path $programme | Out-Null
$cible = Join-Path $programme "serveur-$Serveur$exe"
Copy-Item -Force $Binaire $cible
Copy-Item -Force (Join-Path $PSScriptRoot 'sauvegarder.ps1'), (Join-Path $PSScriptRoot 'restaurer.ps1'), (Join-Path $PSScriptRoot 'lancer.ps1') $programme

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

Start-Sleep -Seconds 5
try {
  $sante = Invoke-RestMethod -Uri "http://localhost:$port/sante" -TimeoutSec 20
  Etape "Le serveur répond : $sante"
} catch {
  Write-Warning "Le serveur ne répond pas encore : voir $(Join-Path $journaux "$Serveur.log")"
}
Etape 'Fini. Suite : serveur-ecole.exe --config <configuration> installer <fichier.json> (D-041).'
