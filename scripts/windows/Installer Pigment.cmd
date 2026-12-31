@echo off
rem Double-cliquer ici (D-117). Le detail est dans installer-tout.ps1.
chcp 65001 >nul
title Installation de Pigment
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0installer-tout.ps1" %*
if errorlevel 1 (
  echo.
  echo   L'installation s'est arretee. Le message est au-dessus.
  if not defined PIGMENT_SANS_PAUSE pause
  exit /b 1
)
if not defined PIGMENT_SANS_PAUSE timeout /t 8 >nul
