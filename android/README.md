# Music Player — Android (Test Version)

> **Status: Experimental Test Version (`v0.24.7-android-test.3`)**
> Full feature-parity native Android companion app built with **Kotlin + Jetpack Compose + Material 3 + AndroidX Media3 (`ExoPlayer` + `MediaSessionService` + HLS)**, synchronized with the primary Windows desktop app.

## Features (Full Windows Parity)
- **Background & Lock-Screen Playback**: Media3 `MediaSessionService`, notification/Bluetooth AVRCP controls, audio focus, auto-pause on headphone disconnect, loudness normalization (`LoudnessEnhancer`), Resume Playback on launch, Playback Speed (`0.75×–2.0×`) & Sleep Timer.
- **Universal Importer (Spotify + YouTube + Text)**: Import public **Spotify** playlists, albums & tracks (keyless embed + official API or encrypted optional credentials), **YouTube / YouTube Music / Shorts** links, and plain-text `Artist - Title` lists with automatic YouTube matching & offline download.
- **Followed Playlists**: Follow YouTube playlists and automatically sync newly added tracks (with optional auto-download).
- **Native YouTube Engine (Pure Kotlin)**: Home Discovery Feed (Recommended + Trending), Grid/List views, Innertube search, chunked streaming (`YouTubeDataSource` with IPv4-preferred DNS, 0-byte guard & automatic Media3 HLS fallback), configurable download quality (`Best`–`128k`), and **Alternative Source Picker**.
- **Local Library & Storage Tools**: `MediaStore.Audio.Media` + offline downloads scanner, **SHA-256 Duplicate File Cleaner**, partial download cleaner, per-playlist & global favorites, and track blocklist.
- **Synced Lyrics**: **LRCLIB** + **YouTube Timed Captions** fallback + local `.lrc` cache + preferred language selector.
- **Full Listening Stats Dashboard**: 4 KPI cards, Dual Spotlights (#1 Track & #1 Artist), 14-day interactive Plays/Minutes trend chart + streak + peak day, Time-of-Day listening rhythm, Top Tracks/Artists/Playlists/Albums, Least Played, and Stats Reset.
- **Appearance**: 5 base themes (`Dark`, `Midnight`, `Pure Black`, `Plum`, `Forest`), 7 accent presets, Dynamic Artwork Theme, Custom Wallpaper picker, Backdrop Blur/Dim sliders, Plus Jakarta Sans / System font toggle, Compact Rows & Quick Picks toggle.
- **Portable Backup v2 + Cloud Sync + Updates**: 1:1 Windows-compatible JSON backup export/import, 5 rolling local snapshots, GitHub Gist Cloud Sync (`music-player-sync.json`, Android Keystore AES-256-GCM), and in-app Android release update checker.

## Build & Install
Requires JDK 17 and Android SDK (API 35):

```powershell
cd android
.\gradlew.bat testDebugUnitTest assembleRelease --no-daemon
adb install -r app\build\outputs\apk\release\MusicPlayer-0.24.7-android-test.3.apk
```
