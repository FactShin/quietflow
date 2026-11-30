@echo off
rem Tests each standalone installer in dist\: silent install just for this user into a test folder
rem (no shortcuts, no autostart), then checks
rem   - the program is built for the right kind of PC,
rem   - it starts and answers (MCP),
rem   - speech recognition works from the bundled Whisper alone (a fresh, empty data folder, so
rem     nothing downloaded earlier can be used): the test recording tools\test-speech.wav must
rem     come back with the words "Tuesday" and "door",
rem and uninstalls again.
rem Usage: tools\test-windows-installer.cmd [arm64|x64|all]
setlocal
cd /d "%~dp0.."
set WHICH=%1
if "%WHICH%"=="" set WHICH=all
for /f "tokens=2 delims==" %%v in ('findstr /b /c:"version = " Cargo.toml') do set VER=%%~v
set VER=%VER: =%
set VER=%VER:"=%
set FAIL=0
if /I "%WHICH%"=="all" (
  call :one arm64
  call :one x64
) else (
  call :one %WHICH%
)
if "%FAIL%"=="0" (echo ALL INSTALLER TESTS PASSED) else (echo SOME INSTALLER TESTS FAILED)
exit /b %FAIL%

:one
set A=%1
set SETUP=dist\QuietFlow-Setup-%VER%-windows-%A%.exe
set T=%TEMP%\QuietFlowInstallTest-%A%
set D=%TEMP%\QuietFlowInstallTest-data-%A%
echo.
echo ===== %SETUP%
if not exist "%SETUP%" (echo MISSING %SETUP% & set FAIL=1 & exit /b 0)
for %%S in ("%SETUP%") do echo size: %%~zS bytes
if exist "%D%" rmdir /s /q "%D%"
"%SETUP%" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER /NOICONS /TASKS="" /DIR="%T%" /LOG="%TEMP%\QuietFlowInstallTest-%A%.log" || (echo INSTALL FAILED & set FAIL=1 & exit /b 0)
if not exist "%T%\quietflow.exe" (echo PROGRAM MISSING & set FAIL=1 & exit /b 0)
if not exist "%T%\whisper\bin\whisper-cli.exe" (echo WHISPER MISSING & set FAIL=1)
if not exist "%T%\whisper\models\ggml-base.en.bin" (echo SPEECH MODEL MISSING & set FAIL=1)
powershell -NoProfile -Command "$b=[IO.File]::ReadAllBytes('%T%\quietflow.exe'); $o=[BitConverter]::ToInt32($b,60); $m=[BitConverter]::ToUInt16($b,$o+4); $n=@{0xAA64='arm64';0x8664='x64'}[[int]$m]; 'program built for: ' + $n; $w=[IO.File]::ReadAllBytes('%T%\whisper\bin\whisper-cli.exe'); $o=[BitConverter]::ToInt32($w,60); 'whisper built for: ' + @{0xAA64='arm64';0x8664='x64'}[[int][BitConverter]::ToUInt16($w,$o+4)]; if ($n -ne '%A%') { exit 1 }" || (echo WRONG KIND OF PROGRAM & set FAIL=1)
"%T%\quietflow.exe" --mcp < tools\mcp-test.jsonl | findstr /C:"serverInfo" >nul && (echo program starts and answers: OK) || (echo PROGRAM DID NOT ANSWER & set FAIL=1)
set QUIETFLOW_DATA=%D%\data.json
"%T%\quietflow.exe" --transcribe tools\test-speech.wav > "%TEMP%\QuietFlowInstallTest-%A%.txt" 2>&1
set TR=%ERRORLEVEL%
set QUIETFLOW_DATA=
type "%TEMP%\QuietFlowInstallTest-%A%.txt"
findstr /I /C:"Tuesday" "%TEMP%\QuietFlowInstallTest-%A%.txt" >nul || set TR=1
findstr /I /C:"door" "%TEMP%\QuietFlowInstallTest-%A%.txt" >nul || set TR=1
if not "%TR%"=="0" (echo BUNDLED SPEECH RECOGNITION FAILED & set FAIL=1) else (echo bundled speech recognition: OK)
if exist "%D%\whisper" (echo NOTE: something was downloaded into the data folder)
"%T%\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
ping -n 5 127.0.0.1 >nul
if exist "%T%\quietflow.exe" (echo UNINSTALL LEFT FILES & set FAIL=1) else (echo uninstalled: OK)
if exist "%D%" rmdir /s /q "%D%"
exit /b 0
