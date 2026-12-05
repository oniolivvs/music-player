param([switch]$Test, [switch]$SkipBuild, [switch]$SkipDeps)
# Builds Music Player Native (release) with bundled media dependencies (FFmpeg, FFprobe, yt-dlp)
# and packages its standalone NSIS installer:
#   native\target\release\MusicPlayer_<version>_x64-setup.exe
$ErrorActionPreference = "Continue"
$native = Split-Path $PSScriptRoot -Parent
$repo = Split-Path $native -Parent
$version = (Select-String -Path (Join-Path $native "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not $version) { throw "Cannot read version from native/Cargo.toml" }

$bundleBin = Join-Path $native "vendor\bin"
if (-not $SkipDeps) {
  & (Join-Path $PSScriptRoot "fetch-deps.ps1") -CopyToRelease
  if ($LASTEXITCODE -ne 0) { throw "fetch-deps.ps1 failed (exit $LASTEXITCODE)" }
}
foreach ($req in @("ffmpeg.exe", "ffprobe.exe", "yt-dlp.exe")) {
  $p = Join-Path $bundleBin $req
  if (-not (Test-Path $p)) {
    throw "Bundled media dependency missing: $p (run native\installer\fetch-deps.ps1)"
  }
}

if (-not $SkipBuild) {
  # Strip build-machine usernames & local paths from embedded panic strings.
  $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
  $env:CARGO_ENCODED_RUSTFLAGS = (@(
    "--remap-path-prefix=$($env:USERPROFILE)=~",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$repo=music-player"
  ) -join [char]0x1F)
  Push-Location $native
  try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
  } finally {
    Pop-Location
  }
}

$makensis = @(
  $env:MAKENSIS,
  (Get-Command makensis -ErrorAction SilentlyContinue).Source,
  "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
  "$env:ProgramFiles\NSIS\makensis.exe",
  "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $makensis) { throw "makensis not found (install NSIS or set MAKENSIS)" }

$defines = @("/DVERSION=$version", "/DBUNDLE_BIN=$bundleBin")
if ($Test) { $defines += "/DTEST" }
Push-Location $PSScriptRoot
try {
  & $makensis /V2 @defines "music-player.nsi"
  if ($LASTEXITCODE -ne 0) { throw "makensis failed (exit $LASTEXITCODE)" }
} finally {
  Pop-Location
}

$setup = Join-Path $native "target\release\MusicPlayer_${version}_x64-setup.exe"
if (-not (Test-Path $setup)) { throw "Expected installer missing: $setup" }
$hash = (Get-FileHash -Path $setup -Algorithm SHA256).Hash.ToLowerInvariant()
$shaFile = "$setup.sha256"
Set-Content -Path $shaFile -Value "$hash  MusicPlayer_${version}_x64-setup.exe" -Encoding ascii -NoNewline
Write-Output "Built: $setup ($((Get-Item $setup).Length) bytes)"
Write-Output "SHA256: $hash"
