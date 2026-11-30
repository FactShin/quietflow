@echo off
rem Uploads QuietFlow's code to GitHub: the main branch and this version's tag. GitHub's own build
rem (.github\workflows\release.yml) then makes every installer and adds it to the version's release.
rem Installers built on this PC are never uploaded: they contain this PC's folder names.
rem The target is "<your account>/quietflow" for whichever account gh is signed in to; pass
rem "owner/name" as the first argument to choose another. No account name is stored in this file.
setlocal
cd /d "%~dp0.."
rem Versions are dated in UTC, so they don't show this PC's time zone.
set TZ=UTC0
set REPO=
set MODE=%1
if /I "%MODE%"=="--dry-run" (set REPO=%2) else (set REPO=%1)
if not defined REPO for /f "delims=" %%u in ('gh api user --jq .login 2^>nul') do set REPO=%%u/quietflow
if not defined REPO if /I not "%MODE%"=="--dry-run" (
  echo Signing in to GitHub... & gh auth login --hostname github.com --git-protocol https --web -s workflow || goto :fail
  for /f "delims=" %%u in ('gh api user --jq .login') do set REPO=%%u/quietflow
)
if not defined REPO set REPO=YOUR-ACCOUNT/quietflow
for /f "tokens=2 delims==" %%v in ('findstr /b /c:"version = " Cargo.toml') do set VER=%%~v
set VER=%VER: =%
set VER=%VER:"=%
if /I "%MODE%"=="--dry-run" goto :dryrun
gh auth status >nul 2>&1 || (echo Signing in to GitHub... & gh auth login --hostname github.com --git-protocol https --web -s workflow || goto :fail)
rem Uploading the automatic-build file (.github/workflows) needs the "workflow" permission.
gh auth status 2>&1 | findstr /c:"workflow" >nul || (echo GitHub needs one more permission, "workflow". Approve it in the browser... & gh auth refresh -h github.com -s workflow || goto :fail)
gh auth setup-git >nul 2>&1

rem Changes are never saved automatically: a stray file in this folder would be published with
rem them. If anything is unsaved, show it and stop.
set DIRTY=
for /f %%s in ('git status --porcelain') do set DIRTY=1
if defined DIRTY (
  echo These changes are not saved as a version yet:
  git status --short
  echo.
  echo Save them first, then run this again. Nothing was uploaded.
  goto :fail
)

rem Create the repository if it doesn't exist yet. It starts private; making it public is done on GitHub.
gh repo view %REPO% >nul 2>&1 || (gh repo create %REPO% --private --description "Hold-to-talk dictation with the speech and AI services you choose." || goto :fail)

git remote get-url origin >nul 2>&1 || git remote add origin https://github.com/%REPO%.git
git remote set-url origin https://github.com/%REPO%.git

rem Don't overwrite anything already on GitHub.
git fetch origin >nul 2>&1
git rev-parse --verify -q origin/main >nul && (git merge-base --is-ancestor origin/main main || (echo GitHub already has a different main branch; not overwriting it. & goto :fail))

git push -u origin main || goto :fail
rem Only this version's tag, if it has one: GitHub then builds its installers.
git rev-parse -q --verify refs/tags/v%VER% >nul && (git push origin refs/tags/v%VER% || goto :fail)

gh release view v%VER% --repo %REPO% >nul 2>&1 || gh release create v%VER% --repo %REPO% --title "QuietFlow %VER%" --notes-file CHANGELOG.md
echo.
echo Done: https://github.com/%REPO%
echo GitHub's build makes the installers for every system and adds them to the v%VER% release
echo in about half an hour. The Actions tab on GitHub shows how far it is.
pause
exit /b 0

:fail
echo.
echo Upload stopped. Nothing on GitHub was overwritten.
pause
exit /b 1

:dryrun
rem Practice run: shows what would be uploaded and changes nothing.
echo Repository : https://github.com/%REPO%
echo Version    : %VER%
echo New versions not on GitHub yet:
git log --oneline origin/main..main
echo Unsaved changes:
git status --short
echo Tag        : v%VER%
for /f "delims=" %%v in ('gh repo view %REPO% --json visibility --jq .visibility 2^>nul') do echo Visibility : %%v
gh auth status 2>&1 | findstr /c:"workflow" >nul && (echo GitHub permission "workflow": yes) || (echo GitHub permission "workflow": not yet - the upload will ask for it in your browser)
exit /b 0
