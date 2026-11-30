@echo off
setlocal
REM One-click launcher for Operon Mobile (Android via Tauri v2).
REM Builds the Android APK first, then installs & launches on a connected USB-debugging phone.
node "%~dp0run-mobile.mjs" %*
if errorlevel 1 (
    echo.
    echo [run-mobile.bat] Exited with error code %errorlevel%.
    pause
    exit /b %errorlevel%
)
