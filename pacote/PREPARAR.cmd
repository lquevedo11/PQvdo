@echo off
rem Faz o programa e o pacote grafico a partir da sua copia do jogo. Pode ser rodado de novo: o que esta pronto fica.
rem Uso sem perguntas: PREPARAR.cmd "pasta do jogo" (e assim que um launcher chama)
chcp 65001 >nul
title Polar 0.4.0 for Padre Quevedo - preparar
setlocal
for /f "delims==" %%v in ('set LARP_ 2^>nul') do set "%%v="
set "AQUI=%~dp0"
set "BIN=%AQUI%bin"
set "PACOTE=7"
set "JOGO=%~1"
if not defined JOGO if exist "%AQUI%game-dir.txt" set /p JOGO=<"%AQUI%game-dir.txt"
if not defined JOGO set /p "JOGO=Pasta do jogo (a que tem o game_scarlett_master.exe): "
if defined JOGO set "JOGO=%JOGO:"=%"
if "%JOGO:~-1%"=="\" set "JOGO=%JOGO:~0,-1%"
if not exist "%JOGO%\game_scarlett_master.exe" (
  echo Nao achei o game_scarlett_master.exe em "%JOGO%".
  del "%AQUI%game-dir.txt" 2>nul
  goto erro
)
tasklist /fi "imagename eq polar.exe" 2>nul | find /i "polar.exe" >nul && (echo Feche o jogo primeiro. & goto erro)
if not exist "%AQUI%logs" mkdir "%AQUI%logs"

echo.
echo [1/4] Bibliotecas da Microsoft, da NVIDIA e da Intel
if not exist "%BIN%\D3D12\D3D12Core.dll" goto baixar
if not exist "%BIN%\dlss\nvngx_dlss.dll" goto baixar
if not exist "%BIN%\dlss\nvngx_dlssg.dll" goto baixar
if not exist "%BIN%\xess\libxess_fg.dll" goto baixar
goto programa
:baixar
powershell -NoProfile -ExecutionPolicy Bypass -File "%AQUI%scripts\get-runtimes.ps1" -Destination "%BIN%" -Components D3D12,DLSS,Streamline,XeSS
if not "%errorlevel%"=="0" goto erro
rem O Ray Reconstruction e opcional: sem ele o jogo roda igual.
powershell -NoProfile -ExecutionPolicy Bypass -File "%AQUI%scripts\get-runtimes.ps1" -Destination "%BIN%" -Components DLSSRR
copy /y "%BIN%\streamline\nvngx_dlssg.dll" "%BIN%\dlss\" >nul
if not exist "%BIN%\dlss\nvngx_dlssg.dll" goto erro

:programa
echo.
echo [2/4] O programa, a partir do seu jogo
"%BIN%\polar-preparar.exe" pc-program "%JOGO%\game_scarlett_master.exe" "%BIN%\polar.exe" "Polar 0.4.0"
if not "%errorlevel%"=="0" goto erro
>"%AQUI%game-dir.txt" echo %JOGO%

echo.
echo [3/4] O pacote grafico, a partir do seu jogo
set "FEITO=0"
if exist "%BIN%\render.pack.version" set /p FEITO=<"%BIN%\render.pack.version"
if exist "%BIN%\render.pack" if exist "%BIN%\render.pipelines" if "%FEITO%"=="%PACOTE%" (
  echo Ja esta pronto.
  goto ajustes
)
echo Leva de 5 a 15 minutos, so na primeira vez, e precisa de 3 GB livres.
set /a "FIOS=%NUMBER_OF_PROCESSORS%/3"
if %FIOS% lss 2 set "FIOS=2"
set "LARP_SHADER_REPLACE=%BIN%\tools\shader-replace"
"%BIN%\tools\larp-pack.exe" "%JOGO%" "%BIN%\render.new.pack" --wave 32 --jobs %FIOS%
if not "%errorlevel%"=="0" (
  del "%BIN%\render.new.pack" "%BIN%\render.new.pipelines" 2>nul
  goto erro
)
move /y "%BIN%\render.new.pack" "%BIN%\render.pack" >nul
move /y "%BIN%\render.new.pipelines" "%BIN%\render.pipelines" >nul
if exist "%BIN%\render.new.pack" goto erro
if exist "%BIN%\render.new.pipelines" goto erro
>"%BIN%\render.pack.version" echo %PACOTE%
set "LARP_SHADER_REPLACE="

:ajustes
if not exist "%AQUI%data\7952987A\settings.ini" (
  mkdir "%AQUI%data\7952987A" 2>nul
  copy "%AQUI%ajustes.ini" "%AQUI%data\7952987A\settings.ini" >nul
)
if not exist "%AQUI%data\7952987A\settings.ini" goto erro

echo.
echo [4/4] Os shaders para a sua placa
echo Com eles prontos o jogo engasga menos na primeira vez. Demora, e pode ser parado:
echo feche a janela e rode este arquivo de novo depois, que ele segue de onde parou.
if not "%~1"=="" goto fim
choice /c SN /m "Preparar agora"
if errorlevel 2 goto fim
set "LARP_GAME_DIR=%JOGO%"
set "LARP_DATA_DIR=%AQUI%data"
set "LARP_CACHE_DIR=%AQUI%cache"
set "LARP_NO_MODS=1"
set "LARP_PC_RENDER_COMPILE=%NUMBER_OF_PROCESSORS%"
set "LARP_LOG=info"
"%BIN%\polar.exe"
if not "%errorlevel%"=="0" goto erro

:fim
echo.
echo Pronto. Agora e so abrir o JOGAR.cmd.
if "%~1"=="" pause
exit /b 0

:erro
echo.
echo Nao terminou. A mensagem acima diz o motivo.
if "%~1"=="" pause
exit /b 1
