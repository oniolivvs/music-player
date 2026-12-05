param([switch]$CopyToRelease, [switch]$Force)
# Fetches pinned, SHA-256 verified Windows x64 media dependencies bundled inside
# Music Player (`native\vendor\bin\`):
#   - FFmpeg + FFprobe 9.1 essentials (GyanD/codexffmpeg, GPLv3)
#   - yt-dlp 2026.11.23 (yt-dlp/yt-dlp, Unlicense)
# Cached under `native\vendor\download\` (gitignored) so rebuilds & CI are fast.
$ErrorActionPreference = "Stop"

$native = Split-Path $PSScriptRoot -Parent
$downloads = Join-Path $native "vendor\download"
$target = Join-Path $native "vendor\bin"
$manifestPath = Join-Path $target ".deps-manifest.json"

$ffmpegVer = "9.1"
$ffmpegName = "ffmpeg-9.1-essentials_build.7z"
$ffmpegUrl = "https://github.com/GyanD/codexffmpeg/releases/download/$ffmpegVer/$ffmpegName"
$ffmpegSha = "835b9a733445ba7a56a37a26cf7bde84e2f3ce7da2a8ec984276bb2abb1b922c"

$ytdlpVer = "2026.11.23"
$ytdlpName = "yt-dlp-$ytdlpVer.exe"
$ytdlpUrl = "https://github.com/yt-dlp/yt-dlp/releases/download/$ytdlpVer/yt-dlp.exe"
$ytdlpSha = "622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c"

function Get-FileSha256([string]$Path) {
  (Get-FileHash -Path $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Copy-BinToRelease([string]$SrcDir, [string]$NativeDir) {
  $relBin = Join-Path $NativeDir "target\release\bin"
  New-Item -ItemType Directory -Force $relBin | Out-Null
  foreach ($f in @("ffmpeg.exe", "ffprobe.exe", "yt-dlp.exe", "FFMPEG-LICENSE.txt")) {
    $src = Join-Path $SrcDir $f
    if (Test-Path $src) {
      Copy-Item -Path $src -Destination (Join-Path $relBin $f) -Force
    }
  }
  Get-ChildItem -Path $SrcDir -Filter "*.dll" -ErrorAction SilentlyContinue | ForEach-Object {
    Copy-Item -Path $_.FullName -Destination (Join-Path $relBin $_.Name) -Force
  }
  Write-Output "Mirrored bundled tools to: $relBin"
}

$expectedManifest = @{
  ffmpegVersion = $ffmpegVer
  ffmpegSha256  = $ffmpegSha
  ytdlpVersion  = $ytdlpVer
  ytdlpSha256   = $ytdlpSha
}

$alreadyReady = $false
if (-not $Force -and (Test-Path $manifestPath)) {
  try {
    $cur = Get-Content -Path $manifestPath -Raw | ConvertFrom-Json
    $filesOk = (Test-Path (Join-Path $target "ffmpeg.exe")) `
      -and (Test-Path (Join-Path $target "ffprobe.exe")) `
      -and (Test-Path (Join-Path $target "yt-dlp.exe"))
    if ($filesOk `
        -and $cur.ffmpegSha256 -eq $ffmpegSha `
        -and $cur.ytdlpSha256 -eq $ytdlpSha) {
      $alreadyReady = $true
    }
  } catch {}
}

if ($alreadyReady) {
  Write-Output "Bundled media dependencies already staged & verified ($target)."
  if ($CopyToRelease) { Copy-BinToRelease $target $native }
  exit 0
}

New-Item -ItemType Directory -Force $downloads, $target | Out-Null

# 1. Fetch & verify FFmpeg + FFprobe archive
$ffmpegArchive = Join-Path $downloads $ffmpegName
if ($Force -or -not (Test-Path $ffmpegArchive) -or (Get-FileSha256 $ffmpegArchive) -ne $ffmpegSha) {
  Write-Output "Downloading $ffmpegName ($ffmpegVer)..."
  Invoke-WebRequest -Uri $ffmpegUrl -OutFile $ffmpegArchive -UseBasicParsing
}
$actualFf = Get-FileSha256 $ffmpegArchive
if ($actualFf -ne $ffmpegSha) {
  Remove-Item -Force $ffmpegArchive -ErrorAction SilentlyContinue
  throw "SHA-256 mismatch for ${ffmpegName}: expected $ffmpegSha, got $actualFf"
}
Write-Output "Verified $ffmpegName ($($actualFf.Substring(0, 12))...)."

# 2. Fetch & verify yt-dlp.exe
$ytdlpCached = Join-Path $downloads $ytdlpName
if ($Force -or -not (Test-Path $ytdlpCached) -or (Get-FileSha256 $ytdlpCached) -ne $ytdlpSha) {
  Write-Output "Downloading yt-dlp $ytdlpVer..."
  Invoke-WebRequest -Uri $ytdlpUrl -OutFile $ytdlpCached -UseBasicParsing
}
$actualYt = Get-FileSha256 $ytdlpCached
if ($actualYt -ne $ytdlpSha) {
  Remove-Item -Force $ytdlpCached -ErrorAction SilentlyContinue
  throw "SHA-256 mismatch for ${ytdlpName}: expected $ytdlpSha, got $actualYt"
}
Write-Output "Verified yt-dlp.exe ($($actualYt.Substring(0, 12))...)."

# 3. Extract only ffmpeg.exe, ffprobe.exe & LICENSE (skip ffplay.exe / docs to keep installer lean)
$stage = Join-Path $downloads ("extract-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $stage | Out-Null
try {
  $sevenZip = @(
    "$env:ProgramFiles\7-Zip\7z.exe",
    "${env:ProgramFiles(x86)}\7-Zip\7z.exe",
    (Get-Command 7z -ErrorAction SilentlyContinue).Source
  ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

  if ($sevenZip) {
    & $sevenZip e $ffmpegArchive "-o$stage" -y "*/bin/ffmpeg.exe" "*/bin/ffprobe.exe" "*/LICENSE" | Out-Null
  } else {
    tar -xf $ffmpegArchive -C $stage
  }
  if ($LASTEXITCODE -ne 0) { throw "Failed to extract $ffmpegArchive (exit $LASTEXITCODE)" }

  $ffExe = Get-ChildItem -Path $stage -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
  $fpExe = Get-ChildItem -Path $stage -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
  if (-not $ffExe -or -not $fpExe) {
    throw "Extracted archive missing ffmpeg.exe or ffprobe.exe"
  }
  Copy-Item -Path $ffExe.FullName -Destination (Join-Path $target "ffmpeg.exe") -Force
  Copy-Item -Path $fpExe.FullName -Destination (Join-Path $target "ffprobe.exe") -Force

  $lic = Get-ChildItem -Path $stage -Recurse -File | Where-Object { $_.Name -eq "LICENSE" -or $_.Name -eq "LICENSE.txt" } | Select-Object -First 1
  if ($lic) {
    Copy-Item -Path $lic.FullName -Destination (Join-Path $target "FFMPEG-LICENSE.txt") -Force
  }
} finally {
  Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
}

Copy-Item -Path $ytdlpCached -Destination (Join-Path $target "yt-dlp.exe") -Force
$expectedManifest | ConvertTo-Json | Set-Content -Path $manifestPath -Encoding utf8

Get-ChildItem -Path $target -File | Where-Object { $_.Name -ne ".deps-manifest.json" } |
  Select-Object Name, @{N = "MB"; E = { [math]::Round($_.Length / 1MB, 2) } } | Format-Table -AutoSize

if ($CopyToRelease) { Copy-BinToRelease $target $native }
