<#
.SYNOPSIS
  Restaure une sauvegarde de Pigment dans une base NEUVE, puis la compte (D-053).

.DESCRIPTION
    powershell -File restaurer.ps1 -Config C:\ProgramData\Pigment\ecole.env `
      -Fichier C:\ProgramData\Pigment\sauvegardes\<fichier>.dump -Base pigment_ecole_2

  La base en service n'est jamais touchée. La base neuve appartient au rôle de l'application
  et la restauration se fait sous son nom (les tables sont à lui, comme avant). Pour basculer :
  remplacer le nom de la base à la fin de DATABASE_URL dans la configuration, puis redémarrer
  la tâche « Pigment école ». Le mot de passe de « postgres » est demandé s'il n'est pas dans
  postgres.env (ou -AdminUrl).
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)] [string] $Config,
  [Parameter(Mandatory = $true)] [string] $Fichier,
  [Parameter(Mandatory = $true)] [ValidatePattern('^[a-z0-9_]+$')] [string] $Base,
  [string] $AdminUrl = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$valeurs = @{}
foreach ($ligne in Get-Content -Path $Config -Encoding utf8) {
  $l = $ligne.Trim()
  if (-not $l -or $l.StartsWith('#')) { continue }
  $i = $l.IndexOf('=')
  if ($i -gt 0) { $valeurs[$l.Substring(0, $i).Trim()] = $l.Substring($i + 1).Trim() }
}
if (-not (Test-Path $Fichier)) { throw "Introuvable : $Fichier" }
# PowerShell 5.1 (Windows) ne connaît pas $IsWindows ; 7 le connaît partout.
$exe = if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) { '' } else { '.exe' }
$psql = Join-Path $valeurs.PIGMENT_PG_BIN "psql$exe"
$pgRestore = Join-Path $valeurs.PIGMENT_PG_BIN "pg_restore$exe"
# PostgreSQL installé par Pigment : son mot de passe est à côté de la configuration.
$fichierAdmin = Join-Path (Split-Path -Parent $Config) 'postgres.env'
if (-not $AdminUrl -and (Test-Path $fichierAdmin)) {
  $ligne = Get-Content -Path $fichierAdmin -Encoding utf8 | Where-Object { $_ -like 'ADMIN_URL=*' } | Select-Object -First 1
  if ($ligne) { $AdminUrl = $ligne.Substring('ADMIN_URL='.Length).Trim() }
}
if (-not $AdminUrl) {
  $secret = Read-Host 'Mot de passe de l''utilisateur « postgres »' -AsSecureString
  $clair = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret))
  $AdminUrl = 'postgres://postgres:' + [uri]::EscapeDataString($clair) + '@localhost:5432/postgres'
}

# Les options avant l'adresse, et jamais de question (`-w`) : voir installer.ps1 (E-274).
$existe = & $psql -w -tAc "SELECT count(*) FROM pg_database WHERE datname = '$Base'" $AdminUrl
if ($LASTEXITCODE -ne 0) { throw 'PostgreSQL ne répond pas, ou le mot de passe de « postgres » n''est pas le bon.' }
if ("$existe".Trim() -ne '0') { throw "La base $Base existe déjà : choisir un autre nom." }
& $psql -w -qc "CREATE DATABASE $Base OWNER pigment ENCODING 'UTF8' TEMPLATE template0" $AdminUrl
if ($LASTEXITCODE -ne 0) { throw 'Création de la base refusée.' }
$cible = ($valeurs.DATABASE_URL -replace '/[^/]*$', '') + "/$Base"
& $pgRestore -w --no-owner --exit-on-error "--dbname=$cible" $Fichier
if ($LASTEXITCODE -ne 0) { throw 'La restauration a échoué : la base neuve reste à examiner ou à supprimer.' }

$migrations = & $psql -w -tAc 'SELECT count(*) FROM _sqlx_migrations WHERE success' $cible
$compte = @'
SELECT coalesce(sum((xpath('/row/n/text()',
       query_to_xml(format('SELECT count(*) AS n FROM %I.%I', schemaname, relname),
                    false, true, '')))[1]::text::bigint), 0)
  FROM pg_stat_user_tables
'@
$lignes = & $psql -w -tAc $compte $cible
Write-Host "Restaurée : $Base — $("$migrations".Trim()) migrations, $("$lignes".Trim()) lignes."
Write-Host "Pour basculer : mettre /$Base à la fin de DATABASE_URL dans $Config, puis redémarrer la tâche « Pigment école »."
