@echo off
rem Tests the Linux installers inside WSL (Ubuntu 24.04), from Windows.
wsl -d Ubuntu-24.04 -u root --cd "%~dp0.." -- bash tools/linux-test-installers.sh
