<#
.SYNOPSIS
  Installe Pigment sur l'ordinateur qui gardera les données de l'école (D-117) : le serveur, puis
  l'application, qui s'ouvre sur « Créer votre école ». Lancé par « Installer Pigment.cmd ».

.DESCRIPTION
  La fenêtre bleue de Windows demande une autorisation : seul le serveur en a besoin
  (installer.ps1). L'application s'installe pour la personne qui a double-cliqué.
  -SansOuvrir : ne pas ouvrir l'application à la fin (essai).
#>
[CmdletBinding()]
param([switch] $SansOuvrir)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$application = Get-ChildItem $PSScriptRoot -Filter 'Pigment_*-setup.exe' | Sort-Object Name -Descending | Select-Object -First 1
if (-not $application) { throw 'Le dossier est incomplet : l''application (Pigment_…-setup.exe) manque.' }

Write-Host ''
Write-Host '  Pigment s''installe sur cet ordinateur, qui gardera les données de l''école.'
Write-Host '  Répondre « Oui » à la question de Windows, puis attendre.'
Write-Host ''
$journal = Join-Path $env:TEMP 'pigment-installation.log'
Remove-Item $journal -ErrorAction SilentlyContinue
$options = "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $PSScriptRoot 'installer.ps1')`" -Journal `"$journal`""
try {
  $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -PassThru -ArgumentList $options
  # Sans quoi Windows oublie comment il s'est terminé.
  $null = $p.Handle
} catch {
  throw 'Windows n''a pas donné l''autorisation. Recommencer et répondre « Oui », ou demander à la personne qui gère cet ordinateur.'
}
# On suit l'autre fenêtre : chaque étape se dit ici, avec l'heure. On n'attend qu'elle, et pas ce
# qu'elle a lancé (`-Wait` attendrait aussi PostgreSQL, qui ne s'arrête jamais).
$dites = 0
do {
  $fini = $p.HasExited
  $etapes = @()
  if (Test-Path $journal) {
    try { $etapes = @(Get-Content $journal -Encoding utf8 -ErrorAction Stop | Where-Object { $_ -like '==>*' }) } catch { $etapes = @() }
  }
  for (; $dites -lt $etapes.Count; $dites++) { Write-Host "  $(Get-Date -Format 'HH:mm')  $($etapes[$dites].Substring(4))" }
  if (-not $fini) { Start-Sleep -Seconds 1 }
} until ($fini)
if ($p.ExitCode -ne 0) {
  Write-Host ''
  if (Test-Path $journal) { Get-Content $journal -Encoding utf8 | Select-Object -Last 25 | Write-Host }
  throw "Le serveur ne s'est pas installé. Tout est écrit dans $journal"
}

Write-Host "  $(Get-Date -Format 'HH:mm')  L'application s'installe."
Get-Process -Name 'Pigment' -ErrorAction SilentlyContinue | Stop-Process -Force
$p = Start-Process -FilePath $application.FullName -ArgumentList '/S' -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "L'application ne s'est pas installée (code $($p.ExitCode))." }
$pigment = Join-Path $env:LOCALAPPDATA 'Pigment\Pigment.exe'
if (-not (Test-Path $pigment)) { throw "L'application s'est installée, mais elle est introuvable : $pigment" }

Write-Host ''
Write-Host '  C''est fait. Pigment s''ouvre : il reste à créer l''école.'
if (-not $SansOuvrir) { Start-Process -FilePath $pigment }
