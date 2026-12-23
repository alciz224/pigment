<#
.SYNOPSIS
  Lance le serveur Pigment et le relance s'il s'arrête (tâche « Pigment école », D-054).
#>
param(
  [Parameter(Mandatory = $true)] [string] $Binaire,
  [Parameter(Mandatory = $true)] [string] $Config,
  [int] $Pause = 15
)
while ($true) {
  & $Binaire --config $Config
  # Arrêt (base pas encore prête, panne) : on attend un peu et on relance. Le motif est dans
  # le journal du serveur (JOURNAL_FICHIER de la configuration).
  Start-Sleep -Seconds $Pause
}
