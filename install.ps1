# Music Player — Windows installer.
#
# Recommended (safer for Windows SmartScreen / AMSI than piping straight to iex):
#   Download the latest MusicPlayer_*_x64-setup.exe directly from GitHub Releases,
#   or save and inspect this script first:
#     Invoke-WebRequest -Uri https://raw.githubusercontent.com/oniolivvs/music-player/main/install.ps1 -OutFile install.ps1
#     .\install.ps1
#
# Downloads the latest (or pinned) release from GitHub, verifies its SHA-256
# digest against the GitHub release metadata, and runs the NSIS setup.exe
# (or extracts the portable zip when MP_PORTABLE=1).
# Env: $env:MP_VERSION = "vX.Y.Z" to pin a version.
#      $env:GITHUB_TOKEN = "ghp_..." for a private repo.
#      $env:MP_PORTABLE = "1" to download the portable zip instead of the installer.
#      $env:MP_INSTALL_TOOLS = "1" to also download optional yt-dlp + FFmpeg binaries
#        (NOT required: Music Player includes a native Rust YouTube/audio engine;
#         unsigned third-party binaries may be blocked by Windows Smart App Control).

$ErrorActionPreference = 'Stop'

$repo  = 'oniolivvs/music-player'
$app   = 'MusicPlayer'
$api   = "https://api.github.com/repos/$repo/releases"

$headers = @{ Accept = 'application/vnd.github+json' }
if ($env:GITHUB_TOKEN) { $headers['Authorization'] = "Bearer $env:GITHUB_TOKEN" }

function Say($msg)  { Write-Host ":: $msg" -ForegroundColor Magenta }
function Die($msg)  { Write-Host "error: $msg" -ForegroundColor Red; exit 1 }

# --- Prerequisites ---

function Install-VCRedist {
    $regPath = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\x64"
    if (-not (Test-Path $regPath)) {
        Say "Installing Visual C++ Redistributable..."
        $vcUrl = "https://aka.ms/vs/17/release/vc_redist.x64.exe"
        $vcExe = Join-Path $tmp.FullName "vc_redist.x64.exe"
        Invoke-WebRequest -Uri $vcUrl -OutFile $vcExe
        Start-Process -FilePath $vcExe -ArgumentList "/install /quiet /norestart" -Wait
    } else {
        Say "Visual C++ Redistributable is already installed."
    }
}

function Install-WebView2 {
    $regPath1 = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    $regPath2 = "HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    if (-not (Test-Path $regPath1) -and -not (Test-Path $regPath2)) {
        Say "Installing WebView2 Runtime..."
        $wvUrl = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
        $wvExe = Join-Path $tmp.FullName "MicrosoftEdgeWebview2Setup.exe"
        Invoke-WebRequest -Uri $wvUrl -OutFile $wvExe
        Start-Process -FilePath $wvExe -ArgumentList "/silent /install" -Wait
    } else {
        Say "WebView2 Runtime is already installed."
    }
}

function Assert-AssetSha256($filePath, $assetObj) {
    $digest = $assetObj.digest
    if (-not $digest -or $digest -notmatch '^sha256:([0-9a-fA-F]{64})$') {
        Say "No SHA-256 digest published on GitHub asset metadata — skipping checksum check."
        return
    }
    $expected = $matches[1].ToLowerInvariant()
    $actual = (Get-FileHash -Path $filePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        Remove-Item -Force $filePath -ErrorAction SilentlyContinue
        Die "SHA-256 mismatch for $(Split-Path $filePath -Leaf): expected $expected, got $actual."
    }
    Say "SHA-256 verified ($($actual.Substring(0, 12))...)."
}

function Install-Tools {
    $binDir = Join-Path $env:LOCALAPPDATA "$app\bin"
    if (-not (Test-Path $binDir)) { New-Item -ItemType Directory -Path $binDir -Force | Out-Null }

    # Optional tools live in the private app bin folder — do NOT modify the global User PATH.
    $ytdlpExe = Join-Path $binDir "yt-dlp.exe"
    if (-not (Test-Path $ytdlpExe)) {
        Say "Downloading optional yt-dlp..."
        Invoke-WebRequest -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile $ytdlpExe
    }

    $ffmpegExe = Join-Path $binDir "ffmpeg.exe"
    if (-not (Test-Path $ffmpegExe)) {
        Say "Downloading optional FFmpeg..."
        $ffmpegZip = Join-Path $tmp.FullName "ffmpeg.zip"
        Invoke-WebRequest -Uri "https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip" -OutFile $ffmpegZip
        Say "Extracting FFmpeg..."
        Expand-Archive -Path $ffmpegZip -DestinationPath $tmp.FullName -Force
        $extractedFfmpeg = Get-ChildItem -Path $tmp.FullName -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
        if ($extractedFfmpeg) {
            Copy-Item -Path $extractedFfmpeg.FullName -Destination $ffmpegExe -Force
            $extractedFfprobe = Get-ChildItem -Path $tmp.FullName -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
            if ($extractedFfprobe) {
                Copy-Item -Path $extractedFfprobe.FullName -Destination (Join-Path $binDir "ffprobe.exe") -Force
            }
        }
    }
    Say "Optional tools stored privately in $binDir (User PATH left untouched)."
}

# --- pick the release ---
if ($env:MP_VERSION) {
    $relUrl = "$api/tags/$env:MP_VERSION"
} else {
    $relUrl = "$api/latest"
}

Say "Fetching release info..."
try {
    $json = Invoke-RestMethod -Uri $relUrl -Headers $headers
} catch {
    Die "Cannot reach GitHub (private repo? set `$env:GITHUB_TOKEN)."
}

$assetObjs = @($json.assets | Where-Object { $_.browser_download_url })
if (-not $assetObjs) { Die "No downloadable assets in this release — build one first (push a v* tag)." }

$tmp = New-Item -ItemType Directory -Path (Join-Path $env:TEMP "mp-install-$(Get-Random)") -Force

try {
    Install-VCRedist
    Install-WebView2
    if ($env:MP_INSTALL_TOOLS -eq '1') {
        Install-Tools
    } else {
        Say "Skipping optional yt-dlp/FFmpeg (built-in Rust YouTube engine enabled; set MP_INSTALL_TOOLS=1 to add them)."
    }

    if ($env:MP_PORTABLE -eq '1') {
        # --- Portable zip mode ---
        $zipAsset = $assetObjs | Where-Object { $_.browser_download_url -match '\.zip$' -and $_.browser_download_url -match 'windows' } | Select-Object -First 1
        if (-not $zipAsset) { Die "No portable Windows zip found in this release." }
        $zipFile = Join-Path $tmp.FullName "music-player.zip"
        Say "Downloading portable zip..."
        Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zipFile -Headers $headers
        Assert-AssetSha256 $zipFile $zipAsset

        $installDir = Join-Path $env:LOCALAPPDATA $app
        Say "Extracting to $installDir..."
        if (Test-Path $installDir) { Remove-Item -Recurse -Force $installDir }
        Expand-Archive -Path $zipFile -DestinationPath $installDir -Force

        Say "Done — portable install at $installDir"
    } else {
        # --- NSIS installer mode (default) ---
        $exeAsset = $assetObjs | Where-Object { $_.browser_download_url -match '-setup\.exe$' -or ($_.browser_download_url -match '\.exe$' -and $_.browser_download_url -match 'setup') } | Select-Object -First 1
        if (-not $exeAsset) {
            # Fallback: try any .exe
            $exeAsset = $assetObjs | Where-Object { $_.browser_download_url -match '\.exe$' } | Select-Object -First 1
        }
        if (-not $exeAsset) { Die "No Windows installer (.exe) found in this release." }

        $exeFile = Join-Path $tmp.FullName "music-player-setup.exe"
        Say "Downloading installer..."
        Invoke-WebRequest -Uri $exeAsset.browser_download_url -OutFile $exeFile -Headers $headers
        Assert-AssetSha256 $exeFile $exeAsset

        Say "Running installer..."
        Start-Process -FilePath $exeFile -Wait

        Say "Done — find Music Player in your Start menu."
    }
} finally {
    Remove-Item -Recurse -Force $tmp.FullName -ErrorAction SilentlyContinue
}
