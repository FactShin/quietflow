@echo off
rem Builds QuietFlow's standalone Windows installers.
rem Usage (from the app folder):  tools\windows-installer.cmd [arm64|x64|all]     (default: all)
rem Output: dist\QuietFlow-Setup-<version>-windows-arm64.exe and ...-windows-x64.exe
rem Each program is built for its own kind of PC explicitly (--target), so it doesn't matter
rem whether this PC, or the command window, is ARM64 or x64.
setlocal
cd /d "%~dp0.."
set WHICH=%1
if "%WHICH%"=="" set WHICH=all
for /f "tokens=2 delims==" %%v in ('findstr /b /c:"version = " Cargo.toml') do set VER=%%~v
set VER=%VER: =%
set VER=%VER:"=%

set ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" set ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe
if not exist "%ISCC%" (
  echo Inno Setup 6 not found. Install it with:  winget install JRSoftware.InnoSetup
  exit /b 1
)
rem Speech program, runtime files and speech model that the installers carry.
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fetch-installer-payload.ps1 %WHICH% || exit /b 1
rem Installer pictures (kept in assets\icons; drawn by the app if missing).
if not exist assets\icons\wizard-large.bmp (
  cargo build || exit /b 1
  target\debug\quietflow.exe --write-icons assets\icons >nul || exit /b 1
)

if /I "%WHICH%"=="all" (
  call :one arm64 || exit /b 1
  call :one x64 || exit /b 1
) else (
  call :one %WHICH% || exit /b 1
)
echo.
echo Installers written to dist\
dir /b dist\QuietFlow-Setup-%VER%-*.exe
exit /b 0

:one
set A=%1
if /I "%A%"=="arm64" (set TRIPLE=aarch64-pc-windows-msvc) else (set TRIPLE=x86_64-pc-windows-msvc)
rustup target add %TRIPLE% >nul 2>&1
cargo build --release --target %TRIPLE% || exit /b 1
echo == %A% installer (program built for %TRIPLE%)
"%ISCC%" /Qp /DArch=%A% /DAppVersion=%VER% /DExeDir=..\..\target\%TRIPLE%\release installer\windows\quietflow.iss || exit /b 1
exit /b 0
