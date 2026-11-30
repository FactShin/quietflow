@echo off
rem Checks the x64 Linux installers inside WSL on an ARM PC (without running them), from Windows.
wsl -d Ubuntu-24.04 -u root --cd "%~dp0.." -- bash tools/linux-verify-other-arch.sh
