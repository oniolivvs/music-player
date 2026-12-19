# <img src="native/assets/icon.png" width="32" height="32" alt="Music Player" valign="middle"> Music Player

A **native, local-first music player** for **Windows**, **Linux**, and **Android**.

- **Windows 10/11 & Linux (x86_64 — X11 & Wayland)**: pure native Rust desktop app (`native/` — `egui` + `glow` + `rodio`, zero WebView2/Electron) built from one single shared codebase so Windows and Linux stay 100% feature-identical.
- **Android**: native Kotlin + Jetpack Compose + Media3 app in [`android/`](android/) kept in strict feature parity with the desktop builds.

## Install

Prebuilt **Windows** (`.exe`), **Linux** (`.deb` + `.tar.gz`), and **Android** (`.apk`) packages are produced together inside **one unified GitHub Release** by the release workflow.

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/oniolivvs/music-player/main/install.ps1 | iex
```

Or download and run `MusicPlayer_*_x64-setup.exe` from the release page. Once the manifests in [`winget/`](winget/) are published: `winget install oniolivvs.MusicPlayer`.

**Linux (all distros, x86_64):**

```bash
curl -fsSL https://raw.githubusercontent.com/oniolivvs/music-player/main/install.sh | bash
```

Or on Debian / Ubuntu:

```bash
sudo apt install ./MusicPlayer_*_amd64.deb
```

See [`linux/README.md`](linux/README.md) for Linux native integration (MPRIS2, Wayland/X11, keyring, Discord IPC) and build-from-source instructions.

The built-in YouTube engine works without extra binaries. `yt-dlp` and `FFmpeg` are bundled on Windows and auto-installable into `~/.local/bin` on Linux from Settings → Dependencies.

## Build from source

Install the [Tauri v2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/),
then run `npm install` and `npm run build`.

## What it does

- Plays your **local audio files** (mp3, flac, wav, ogg/opus, m4a, aac) through a
  real native audio engine (Rust `rodio` → system audio device), not a WebView `<audio>`.
- Manages **playlists** (create / edit / reorder / import), mixing local files
  and online tracks freely. The hot bar keeps playlist import separate from
  single-video music import and asks whether the imported playlist should be followed.
- **Portable backups** export/import settings, playlists, library metadata,
  follows, history, listening statistics and online-track metadata as JSON.
  Audio files are never embedded in a backup.
- **YouTube integration via yt-dlp** (same approach as the owner's
  `play_yt_audio.sh` desktop script — personal use):
  - **Search**: type in the search bar and press Enter to search YouTube; results
    show thumbnail + channel and can be played or added to playlists.
  - **Playlist import**: use *Import playlist* in the hot bar, choose whether to
    follow future tracks, then import selected tracks into a new or existing playlist.
  - **Music import**: *Import video* accepts exactly one YouTube video at a time;
    playlist URLs are intentionally handled only by the dedicated playlist flow.
  - **Instant streaming**: tracks stream over HTTP range requests straight into
    the rodio engine (no full download first); resolved stream URLs are cached
    and the next queue entry is pre-resolved + pre-queued for gapless playback.
  - **Local downloads**: right-click → *⬇ Download locally* (or tick *Save
    locally* when importing a playlist) saves tracks as mp3 via yt-dlp into the
    Settings → Downloads folder (default `~/Music/MusicPlayer`), auto-adds that
    folder as a source and swaps playlist entries to the local files.
- **System media integration (Windows SMTC & Linux MPRIS2)**: OS media flyouts,
  media keys, `playerctl`, and Bluetooth/USB headset controls see the current
  track and control playback.
- Optionally **syncs YouTube Music library metadata** (playlists, likes) read-only via
  Google OAuth2 — as organizational reference only. See `docs/oauth-sync.md`.

> ⚠️ **Note (2026-07)**: an earlier revision of this README declared a hard
> "no yt-dlp / no stream extraction" compliance boundary. That decision was
> reversed by the project owner, who explicitly requested yt-dlp-based search,
> import and streaming modeled on their own download script. Be aware that
> stream extraction sits outside YouTube's Terms of Service; this stays a
> personal-use tool. The native engine needs no external executable; `yt-dlp`
> remains an optional fallback.

## Architecture

```
music-player/
├── src/                    Frontend (static, no bundler — uses window.__TAURI__)
│   ├── index.html          Layout: library · playlists · player bar
│   ├── main.js             IPC to the Rust core + UI wiring (browser-mock fallback)
│   ├── playlists.js        Playlist CRUD helpers
│   ├── settings.js         Settings defaults, themes and accent colors
│   ├── store.js            Tauri IPC wrapper with localStorage fallback
│   └── style.css
├── src-tauri/              Native core (Rust)
│   ├── src/
│   │   ├── main.rs         Tauri app, command handlers, self-update + version switching
│   │   ├── audio.rs        Audio engine: dedicated thread + mpsc + rodio Sink (epoch-tagged)
│   │   ├── stream.rs       HTTP range-request Read+Seek source (instant streaming)
│   │   ├── youtube.rs      yt-dlp bridge: search, playlists, URL resolve+cache, downloads
│   │   ├── mpris.rs        Windows SMTC media controls (souvlaki)
│   │   ├── rpc.rs          Discord Rich Presence (IPC, auto-reconnect)
│   │   ├── library.rs      Filesystem scan + tag reading (lofty)
│   │   ├── store.rs        Generic JSON key-value persistence (atomic writes)
│   │   └── importer.rs     Spotify playlist/album import (public embed scraping)
│   ├── Cargo.toml
│   ├── build.rs
│   └── tauri.conf.json
└── docs/
    └── oauth-sync.md       Google OAuth2 read-only metadata sync design (roadmap #4)
```

Module boundaries (each folder = one responsibility):
- **audio** — decode + output only. No knowledge of the library or UI.
- **library** — filesystem + tags only. Returns plain `Track` structs.
- **youtube** — yt-dlp orchestration: search, resolve, download, cache.
- **stream** — HTTP range-request adapter for remote audio.
- **frontend** — rendering + user intent. Talks to the core via `invoke(...)`.
- **sync** (docs only, not yet wired) — read-only metadata bridge, isolated from playback.

## Prerequisites

- Windows 10/11 with WebView2
- **Rust** stable with the MSVC toolchain — <https://rustup.rs>
- **Node.js** ≥ 18
- Microsoft C++ Build Tools, as listed in the
  [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/)

## Build & run

```powershell
npm install
npm test
npm run dev
npm run build
```

## Roadmap (opt-in, in order)

1. ~~Native folder picker (`tauri-plugin-dialog`)~~ ✅ done.
2. ~~Playlist persistence to app-data JSON~~ ✅ done (`playlists.json` in the app data
   dir, written atomically by the Rust backend; localStorage only as browser fallback).
3. ~~Gapless playback + ReplayGain loudness~~ ✅ done (engine pre-queues the next
   track into the same sink; per-track `amplify()` from ReplayGain tags; 20 ms
   anti-click fade-in). True crossfade is out — it needs a mixing layer rodio's
   sequential `Sink` doesn't provide.
4. Google OAuth2 read-only metadata sync (`docs/oauth-sync.md`) — needs a
   user-provided Google Cloud Client ID.
5. Optional official YouTube IFrame provider (separate, opt-in).

## Versioning / GitHub

Standard workflow for a desktop app (releases + CI). Create the remote with:

```bash
gh repo create music-player --source=. --remote=origin --push
```
