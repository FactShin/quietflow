# Gathers what the Windows installers carry so a new PC needs no downloads for speech:
#   installer\windows\payload\<arch>\whisper\bin\   whisper-cli.exe, whisper-server.exe (keeps the model loaded
#                                                   between dictations) + their DLLs + the Visual C++ runtime DLLs
#   installer\windows\payload\models\               ggml-base.en.bin (the default English speech model)
# Usage: powershell -ExecutionPolicy Bypass -File tools\fetch-installer-payload.ps1 [arm64|x64|all]
param([string]$Arch = 'all')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$root = Split-Path -Parent $PSScriptRoot
$payload = Join-Path $root 'installer\windows\payload'
$archs = if ($Arch -eq 'all') { @('arm64', 'x64') } else { @($Arch) }
$assets = @{ arm64 = 'whisper-bin-win-cpu-arm64.zip'; x64 = 'whisper-bin-x64.zip' }
$keep = @('whisper-cli.exe', 'whisper-server.exe', 'whisper.dll', 'ggml.dll', 'ggml-base.dll', 'ggml-cpu.dll', 'SDL2.dll')

# The speech model (shared by both installers). Reuse the copy QuietFlow already downloaded if there is one.
$models = Join-Path $payload 'models'
New-Item -ItemType Directory -Force -Path $models | Out-Null
$model = Join-Path $models 'ggml-base.en.bin'
if (-not (Test-Path $model)) {
  $have = Join-Path $env:APPDATA 'QuietFlow\whisper\ggml-base.en.bin'
  if (Test-Path $have) { Copy-Item $have $model; "model: copied from QuietFlow's downloads" }
  else {
    Invoke-WebRequest 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin' -OutFile "$model.part" -UseBasicParsing
    Move-Item "$model.part" $model
    "model: downloaded"
  }
} else { "model: already there" }
"model size: {0:N0} MB" -f ((Get-Item $model).Length / 1MB)

# Newest whisper.cpp release that has the program for each kind of PC.
$headers = @{ 'User-Agent' = 'QuietFlow-build' }
# On GitHub's build machines, use the workflow's token so the shared address isn't rate-limited.
if ($env:GITHUB_TOKEN) { $headers['Authorization'] = "Bearer $env:GITHUB_TOKEN" }
$releases = Invoke-RestMethod 'https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15' -Headers $headers
$vsw = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vsw -all -products * -property installationPath | Select-Object -First 1

foreach ($a in $archs) {
  $bin = Join-Path $payload "$a\whisper\bin"
  if ((Test-Path (Join-Path $bin 'whisper-cli.exe')) -and (Test-Path (Join-Path $bin 'whisper-server.exe'))) { "${a}: whisper already there"; continue }
  $name = $assets[$a]
  $url = $null; $tag = $null
  foreach ($r in $releases) { foreach ($as in $r.assets) { if (-not $url -and $as.name -eq $name) { $url = $as.browser_download_url; $tag = $r.tag_name } } }
  if (-not $url) { throw "No $name in recent whisper.cpp releases" }
  $tmp = Join-Path ([IO.Path]::GetTempPath()) "qf-payload-$a"
  if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
  New-Item -ItemType Directory -Force -Path $tmp | Out-Null
  $zip = Join-Path $tmp $name
  Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
  Expand-Archive $zip -DestinationPath (Join-Path $tmp 'x') -Force
  $cli = Get-ChildItem (Join-Path $tmp 'x') -Recurse -Filter 'whisper-cli.exe' | Select-Object -First 1
  if (-not $cli) { throw "$name has no whisper-cli.exe" }
  New-Item -ItemType Directory -Force -Path $bin | Out-Null
  Get-ChildItem $cli.DirectoryName -File | Where-Object { $keep -contains $_.Name -or $_.Name -like 'libomp*.dll' -or $_.Name -like 'ggml-*.dll' } |
    ForEach-Object { Copy-Item $_.FullName $bin }
  # The Visual C++ runtime the program needs, copied next to it (Microsoft's "app-local" deployment),
  # so it runs on a PC that never installed the Visual C++ Redistributable.
  # Microsoft.VC143.CRT with Visual Studio 2022, a newer number with later versions.
  $crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\$a\Microsoft.VC14*.CRT" -Directory -ErrorAction SilentlyContinue | Select-Object -Last 1
  if (-not $crt) { throw "Visual C++ runtime files for $a not found under $vs\VC\Redist\MSVC" }
  Get-ChildItem $crt.FullName -Filter '*.dll' | ForEach-Object { Copy-Item $_.FullName $bin }
  $omp = Get-ChildItem "$vs\VC\Redist\MSVC\*\$a\Microsoft.VC14*.OpenMP.LLVM" -Directory -ErrorAction SilentlyContinue | Select-Object -Last 1
  if ($omp) { Get-ChildItem $omp.FullName -Filter '*.dll' | ForEach-Object { if (-not (Test-Path (Join-Path $bin $_.Name))) { Copy-Item $_.FullName $bin } } }
  Set-Content -Path (Join-Path $bin 'SOURCE.txt') -Value "whisper.cpp $tag ($name), MIT licence (full text in THIRD_PARTY_NOTICES.md): https://github.com/ggml-org/whisper.cpp`r`nVisual C++ runtime: Microsoft Visual C++ Redistributable files, app-local."
  Remove-Item -Recurse -Force $tmp
  "${a}: whisper $tag"
  Get-ChildItem $bin | ForEach-Object { "   {0,-28} {1,8:N0} KB" -f $_.Name, ($_.Length / 1KB) }
}
