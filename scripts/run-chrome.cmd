@echo off
setlocal
node "%~dp0run-chrome.mjs" %*
if errorlevel 1 pause
