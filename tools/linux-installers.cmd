@echo off
rem Builds the Linux installers inside WSL (Ubuntu 24.04), from Windows.  Usage: tools\linux-installers.cmd [x64|arm64|all]
set WHICH=%1
if "%WHICH%"=="" set WHICH=all
wsl -d Ubuntu-24.04 -u root --cd "%~dp0.." -- bash tools/linux-installers.sh %WHICH%
