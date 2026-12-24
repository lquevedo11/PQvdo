@echo off
chcp 65001 >nul
title Polar 0.4.0 for Padre Quevedo
setlocal
for /f "delims==" %%v in ('set LARP_ 2^>nul') do set "%%v="
set "AQUI=%~dp0"
set "FALTA="
for %%f in (game-dir.txt bin\polar.exe bin\render.pack bin\render.pipelines) do if not exist "%AQUI%%%f" set "FALTA=%%f"
if defined FALTA (
  echo Falta %FALTA%. Abra o PREPARAR.cmd primeiro.
  pause
  exit /b 1
)
set /p LARP_GAME_DIR=<"%AQUI%game-dir.txt"
set "LARP_DATA_DIR=%AQUI%data"
set "LARP_CACHE_DIR=%AQUI%cache"
if exist "%AQUI%mods" (set "LARP_MODS_DIR=%AQUI%mods") else set "LARP_NO_MODS=1"
rem Tamanho da tela principal, se for um dos que o jogo aceita
for /f %%r in ('powershell -NoProfile -Command "Add-Type -A System.Windows.Forms;$b=[Windows.Forms.Screen]::PrimaryScreen.Bounds;\"$($b.Width)x$($b.Height)\""') do set "TELA=%%r"
for %%r in (5120x2160 5120x1440 3840x2400 3840x2160 3840x1600 3440x1440 2880x1800 2560x1600 2560x1440 2560x1080 1920x1200 1920x1080 1680x1050 1440x900 1280x800 1280x720) do if "%%r"=="%TELA%" set "LARP_RESOLUTION=%%r"
if not defined LARP_RESOLUTION set "LARP_RESOLUTION=1920x1080"
rem O que cada PC pede, e depois o que voce quiser mudar (larp-ambiente.ini, linhas NOME=valor)
if exist "%AQUI%bin\polar-ambiente.ini" for /f "usebackq eol=; tokens=1* delims==" %%a in ("%AQUI%bin\polar-ambiente.ini") do set "%%a=%%b"
if exist "%AQUI%larp-ambiente.ini" for /f "usebackq eol=; tokens=1* delims==" %%a in ("%AQUI%larp-ambiente.ini") do set "%%a=%%b"
if not exist "%AQUI%cache" mkdir "%AQUI%cache"
if not exist "%AQUI%logs" mkdir "%AQUI%logs"
echo Abrindo em %LARP_RESOLUTION%. O registro fica em logs\play.log.
cd /d "%AQUI%"
"%AQUI%bin\polar.exe" -skipToIIS > "%AQUI%logs\play.log" 2>&1
if not "%errorlevel%"=="0" (
  echo O jogo fechou com o codigo %errorlevel%. As ultimas linhas do registro:
  powershell -NoProfile -Command "Get-Content -LiteralPath 'logs\play.log' -Encoding UTF8 -Tail 8"
  pause
)
