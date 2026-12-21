@echo off
setlocal
REM One-click updater for Operon's embedded LLM model catalog (`models.json`).
REM Syncs context limits, max output tokens, and vision/video flags into
REM `crates/operon-rs/src/providers/data/models.json`.
echo Updating Operon Model Catalog...
node "%~dp0update-model-catalog.mjs" %*
if errorlevel 1 (
    echo.
    echo [update-model-catalog.bat] Failed with error code %errorlevel%.
    pause
    exit /b %errorlevel%
)
echo.
echo Model catalog updated successfully.
pause
