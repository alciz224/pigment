<#
.SYNOPSIS
  Lance le serveur Pigment et le relance s'il s'arrête (tâche « Pigment école », D-054).
#>
param(
  [Parameter(Mandatory = $true)] [string] $Binaire,
  [Parameter(Mandatory = $true)] [string] $Config,
  [int] $Pause = 15
)
# Une ligne d'erreur du serveur n'est pas une erreur de ce script : elle ne doit pas l'arrêter.
$ErrorActionPreference = 'Continue'
# Le serveur écrit en UTF-8.
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch { }
# Un arrêt avant que le serveur ouvre son journal (configuration illisible, programme bloqué par
# Windows) ne laisserait aucune trace : on garde la raison du dernier arrêt à côté (E-275).
$journaux = Join-Path (Split-Path -Parent $Config) 'journaux'
if (-not (Test-Path $journaux)) { $journaux = Split-Path -Parent $Config }
$arret = Join-Path $journaux 'dernier-arret.log'
while ($true) {
  $code = 'jamais lancé'
  try {
    $dit = @(& $Binaire --config $Config 2>&1 | Select-Object -Last 20 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
  } catch { $dit = @("$_") }
  @("$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')  arrêté (code $code)") + $dit | Set-Content -Path $arret -Encoding utf8
  # Base pas encore prête, panne : on attend un peu et on relance.
  Start-Sleep -Seconds $Pause
}
