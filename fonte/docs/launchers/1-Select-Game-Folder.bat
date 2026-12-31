@echo off
setlocal
title Fruki - Step 1: Select Game Folder
set "FRUKI_MOTOR_ROOT=%~dp0"
if "%FRUKI_MOTOR_ROOT:~-1%"=="\" set "FRUKI_MOTOR_ROOT=%FRUKI_MOTOR_ROOT:~0,-1%"

echo ====================================================================
echo  STEP 1: Select the folder containing game_scarlett_master.exe
echo ====================================================================
echo.
powershell.exe -NoProfile -ExecutionPolicy Bypass -STA -Command "Add-Type -AssemblyName System.Windows.Forms; $dlg = New-Object System.Windows.Forms.FolderBrowserDialog; $dlg.Description = 'Select the game folder containing game_scarlett_master.exe'; $dlg.ShowNewFolderButton = $false; if ($dlg.ShowDialog() -eq 'OK') { $sel = $dlg.SelectedPath.TrimEnd('\'); if (Test-Path -LiteralPath (Join-Path $sel 'game_scarlett_master.exe')) { [IO.File]::WriteAllText((Join-Path $env:FRUKI_MOTOR_ROOT 'game-dir.txt'), $sel + \"`r`n\", [Text.UTF8Encoding]::new($false)); Write-Host ('OK! Saved game folder: ' + $sel) -ForegroundColor Green } else { Write-Host ('ERROR: game_scarlett_master.exe not found in: ' + $sel) -ForegroundColor Red; exit 1 } } else { Write-Host 'Cancelled.' -ForegroundColor Yellow; exit 2 }"
if errorlevel 1 (
    echo.
    echo You can also create game-dir.txt manually in this folder with the full path to the game folder.
)
echo.
pause