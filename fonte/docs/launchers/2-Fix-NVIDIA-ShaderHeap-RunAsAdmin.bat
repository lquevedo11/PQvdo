@echo off
setlocal
title Fruki - Step 2: Fix NVIDIA Shader Heap (Run as Administrator)
set "FRUKI_MOTOR_ROOT=%~dp0"
if "%FRUKI_MOTOR_ROOT:~-1%"=="\" set "FRUKI_MOTOR_ROOT=%FRUKI_MOTOR_ROOT:~0,-1%"

net session >nul 2>&1
if errorlevel 1 (
    echo ====================================================================
    echo  ERROR: Please right-click this file and choose:
    echo         "Run as administrator"
    echo ====================================================================
    echo.
    pause
    exit /b 1
)

echo ====================================================================
echo  STEP 2: Set NVIDIA Driver Shader Heap for fruki-motor.exe (prevents 0x887A0005)
echo ====================================================================
echo.
echo  fruki-motor.exe also sets 2048 MiB by itself at a start when the heap is
echo  below 1024 MiB. Use this file to set it before that, or to pick 1024.
echo.
echo  Choose your GPU VRAM size:
echo    [1] 2048 MiB - 12 GB+ VRAM (RTX 3060 12GB, 4070/4080/4090, 5070/5080/5090)
echo    [2] 1024 MiB -  8-10 GB VRAM (RTX 3070, 3080 10GB, 4060/4060 Ti 8GB)
echo.
choice /c 12 /n /m "Press 1 or 2: "
if errorlevel 2 (
    set "HEAP_MB=1024"
) else (
    set "HEAP_MB=2048"
)

echo.
if exist "%FRUKI_MOTOR_ROOT%\fruki-motor.exe" goto :have_fruki
echo ERROR: fruki-motor.exe not found in:
echo   %FRUKI_MOTOR_ROOT%
echo Put this .bat file in the same folder as fruki-motor.exe.
pause
exit /b 1
:have_fruki
echo Applying NVIDIA profile (%HEAP_MB% MiB) to "%FRUKI_MOTOR_ROOT%\fruki-motor.exe"...
"%FRUKI_MOTOR_ROOT%\fruki-motor.exe" nv-profile --mb %HEAP_MB%
echo.
echo Verifying current status:
"%FRUKI_MOTOR_ROOT%\fruki-motor.exe" nv-profile
echo.
echo Done! Now launch one of the Play .bat files normally (NOT as administrator).
echo.
pause