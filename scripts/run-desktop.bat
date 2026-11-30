@echo off
setlocal
REM One-click launcher for Operon Desktop (Tauri v2).
REM Builds the shared UI and `operon` daemon, then starts the Desktop app.
node "%~dp0run-desktop.mjs" %*
if errorlevel 1 (
    echo.
    echo [run-desktop.bat] Exited with error code %errorlevel%.
    pause
    exit /b %errorlevel%
)
