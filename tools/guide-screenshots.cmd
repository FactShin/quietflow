@echo off
rem Takes the README's screenshots with made-up demo data (never your own history), in the light and
rem dark theme: docs\screenshots\<page>-light.png and <page>-dark.png. Build first: cargo build
setlocal
cd /d "%~dp0.."
if not exist docs\screenshots mkdir docs\screenshots
set EXE=target\debug\quietflow.exe
for %%t in (light dark) do (
  for %%p in (home meetings rewrites notepad stats tone vocabulary phrases settings help bar) do (
    %EXE% --demo --theme %%t --screenshot docs\screenshots\%%p-%%t.png --page %%p || exit /b 1
  )
)
dir /b docs\screenshots
