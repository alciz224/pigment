<#
.SYNOPSIS
  Sauvegarde la base du serveur Pigment (D-053) — lancée par la tâche « Pigment sauvegarde »,
  ou à la main : powershell -File sauvegarder.ps1 -Config C:\ProgramData\Pigment\ecole.env

.DESCRIPTION
  Écrit pigment-<base>-AAAAMMJJ-HHMMSS.dump (pg_dump, format personnalisé, compressé), le relit
  (pg_restore --list), garde les -Garder plus récentes (30), et le copie sur une clé USB si
  PIGMENT_COPIE (dans la configuration) désigne un dossier présent.
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)] [string] $Config,
  [int] $Garder = 30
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
foreach ($n in 'DATABASE_URL', 'PIGMENT_SAUVEGARDES', 'PIGMENT_PG_BIN') {
  if (-not $valeurs.ContainsKey($n)) { throw "$n absente de $Config" }
}
# PowerShell 5.1 (Windows) ne connaît pas $IsWindows ; 7 le connaît partout.
$exe = if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) { '' } else { '.exe' }
$pgDump = Join-Path $valeurs.PIGMENT_PG_BIN "pg_dump$exe"
$pgRestore = Join-Path $valeurs.PIGMENT_PG_BIN "pg_restore$exe"
$url = $valeurs.DATABASE_URL
$base = ($url -split '/')[-1] -replace '\?.*$', ''
$dossier = $valeurs.PIGMENT_SAUVEGARDES
New-Item -ItemType Directory -Force -Path $dossier | Out-Null

$fichier = Join-Path $dossier ("pigment-$base-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + '.dump')
$partiel = "$fichier.partiel"
& $pgDump -w --format=custom --compress=6 --no-owner "--file=$partiel" $url
if ($LASTEXITCODE -ne 0) { throw 'pg_dump a échoué.' }
& $pgRestore --list $partiel | Out-Null
if ($LASTEXITCODE -ne 0) { Remove-Item $partiel; throw 'La sauvegarde ne se relit pas.' }
Move-Item $partiel $fichier
Write-Host "Sauvegarde : $fichier ($([math]::Round((Get-Item $fichier).Length / 1KB)) Ko)"

if ($valeurs.ContainsKey('PIGMENT_COPIE') -and (Test-Path $valeurs.PIGMENT_COPIE)) {
  Copy-Item $fichier $valeurs.PIGMENT_COPIE
  Write-Host "Copie : $($valeurs.PIGMENT_COPIE)"
}

Get-ChildItem -Path $dossier -Filter "pigment-$base-*.dump" |
  Sort-Object LastWriteTime -Descending | Select-Object -Skip $Garder |
  Remove-Item -Force
