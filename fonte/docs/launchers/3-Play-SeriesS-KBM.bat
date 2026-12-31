@echo off
setlocal
title Fruki - Series S (Keyboard + Mouse)
set "FRUKI_MOTOR_ROOT=%~dp0"
if "%FRUKI_MOTOR_ROOT:~-1%"=="\" set "FRUKI_MOTOR_ROOT=%FRUKI_MOTOR_ROOT:~0,-1%"

if exist "%FRUKI_MOTOR_ROOT%\fruki-motor.exe" goto :have_fruki
echo ERROR: fruki-motor.exe not found in:
echo   %FRUKI_MOTOR_ROOT%
echo Put this .bat file in the same folder as fruki-motor.exe.
pause
exit /b 1
:have_fruki

rem The game beside fruki-motor.exe first (fruki-motor.exe in the game folder), else the folder in game-dir.txt.
set "FRUKI_MOTOR_GAME_EXE=%FRUKI_MOTOR_ROOT%\game_scarlett_master.exe"
if exist "%FRUKI_MOTOR_GAME_EXE%" goto :have_game
if exist "%FRUKI_MOTOR_ROOT%\game-dir.txt" goto :read_game_dir
echo ERROR: game_scarlett_master.exe is not beside fruki-motor.exe, and there is no game-dir.txt.
echo Put fruki-motor.exe and these .bat files into the game folder,
echo or run 1-Select-Game-Folder.bat to choose the game folder.
pause
exit /b 1

:read_game_dir
rem game-dir.txt is UTF-8 (written by 1-Select-Game-Folder.bat): read it with code page 65001, then restore.
set "FRUKI_MOTOR_OLD_CP="
for /f "tokens=2 delims=:." %%c in ('chcp') do set /a "FRUKI_MOTOR_OLD_CP=%%c"
chcp 65001 >nul
set /p "FRUKI_MOTOR_GAME_DIR="<"%FRUKI_MOTOR_ROOT%\game-dir.txt"
if defined FRUKI_MOTOR_OLD_CP chcp %FRUKI_MOTOR_OLD_CP% >nul
set "FRUKI_MOTOR_GAME_DIR=%FRUKI_MOTOR_GAME_DIR:"=%"
if "%FRUKI_MOTOR_GAME_DIR:~-1%"=="\" set "FRUKI_MOTOR_GAME_DIR=%FRUKI_MOTOR_GAME_DIR:~0,-1%"
set "FRUKI_MOTOR_GAME_EXE=%FRUKI_MOTOR_GAME_DIR%\game_scarlett_master.exe"
if exist "%FRUKI_MOTOR_GAME_EXE%" goto :have_game
echo ERROR: game_scarlett_master.exe not found at:
echo   %FRUKI_MOTOR_GAME_EXE%
echo Please re-run 1-Select-Game-Folder.bat and pick the correct folder.
pause
exit /b 1

:have_game
set "FRUKI_MOTOR_CONTROLS=mnk"
set "FRUKI_MOTOR_PROMPTS=keys"
set "FRUKI_MOTOR_MOUSE_CAMERA=direct"
set "FRUKI_MOTOR_KEYBOARD_DRIVING=1"
set "FRUKI_MOTOR_VEHICLE_AUTO_CENTER=0"
set "FRUKI_MOTOR_DISPLAY_MODE=borderless"
set "FRUKI_MOTOR_PRELOAD_THREADS=high"

echo Starting Fruki (Series S, Keyboard + Mouse)...
echo Game:     %FRUKI_MOTOR_GAME_EXE%
echo Mode:     Keyboard + Mouse (PC key prompts, direct 1:1 mouse, keyboard driving)
echo In-game:  F1 = Settings, F3 = Stats panel, F7 = 1st-Person, Alt+Enter = Fullscreen
echo Settings, saves and logs stay in the Fruki folder (fruki-motor.exe config shows where).
echo.

"%FRUKI_MOTOR_ROOT%\fruki-motor.exe" run "%FRUKI_MOTOR_GAME_EXE%" --console series-s --execute
set "RC=%ERRORLEVEL%"
if "%RC%"=="0" exit /b 0
echo.
echo Fruki ended with code %RC%. Bundling the logs for a bug report:
"%FRUKI_MOTOR_ROOT%\fruki-motor.exe" zip-logs
echo Attach the zip named above to your report. Review it for personal information first.
pause
exit /b %RC%
