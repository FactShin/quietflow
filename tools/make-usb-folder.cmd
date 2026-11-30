@echo off
rem Puts the finished installers in folders ready to copy to a USB drive:
rem   "exe installer"      Windows (x64 and ARM64)
rem   "linux installers"   one subfolder per family of Linux distributions
rem The files are hard links to the ones in dist (no second copy on disk); copying the folders to a
rem USB drive copies the real files.
setlocal
cd /d "%~dp0.."
for /f "tokens=2 delims==" %%v in ('findstr /b /c:"version = " Cargo.toml') do set VER=%%~v
set VER=%VER: =%
set VER=%VER:"=%

if not exist "exe installer" mkdir "exe installer"
del /q "exe installer\QuietFlow-Setup-*.exe" 2>nul
call :link "dist\QuietFlow-Setup-%VER%-windows-x64.exe" "exe installer\QuietFlow-Setup-%VER%-windows-x64.exe"
call :link "dist\QuietFlow-Setup-%VER%-windows-arm64.exe" "exe installer\QuietFlow-Setup-%VER%-windows-arm64.exe"
copy /Y "installer\windows\Read me first.txt" "exe installer\" >nul

set L=linux installers
if exist "%L%" rmdir /s /q "%L%"
mkdir "%L%"
set DEB=%L%\Ubuntu, Debian, Kali, Mint, Pop_OS (.deb)
set RPM=%L%\Fedora, openSUSE, RHEL, Rocky, Alma (.rpm)
set ARCH=%L%\Arch, Manjaro, EndeavourOS, CachyOS (Arch package)
set ANY=%L%\Any Linux (universal installer)
mkdir "%DEB%" "%RPM%" "%ARCH%" "%ANY%"
for %%A in (amd64 arm64) do call :link "dist\quietflow_%VER%_%%A.deb" "%DEB%\quietflow_%VER%_%%A.deb"
for %%A in (x86_64 aarch64) do call :link "dist\quietflow-%VER%-1.%%A.rpm" "%RPM%\quietflow-%VER%-1.%%A.rpm"
for %%A in (x86_64 aarch64) do call :link "dist\quietflow-%VER%-1-%%A.pkg.tar.zst" "%ARCH%\quietflow-%VER%-1-%%A.pkg.tar.zst"
for %%A in (x64 arm64) do call :link "dist\QuietFlow-Setup-%VER%-linux-%%A.run" "%ANY%\QuietFlow-Setup-%VER%-linux-%%A.run"
copy /Y "installer\linux\Read me first.txt" "%L%\" >nul
dir /s /b "exe installer" "%L%"
powershell -NoProfile -Command "'Free on C: {0:N2} GB' -f ((Get-PSDrive C).Free/1GB)"
exit /b 0

:link
if not exist %1 (echo missing %~1 & exit /b 0)
mklink /H %2 %1 >nul || copy /Y %1 %2 >nul
exit /b 0
