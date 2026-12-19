# Music Player — Android (Test Version)

> **Status: Experimental Test Version (`v0.24.7-android-test.2`)**
> Native Android companion app built with **Kotlin + Jetpack Compose + Material 3 + AndroidX Media3 (`ExoPlayer` + `MediaSessionService`)**, kept in sync with the primary Windows desktop app.

## Features
- **Background & Lock-Screen Playback**: Media3 `MediaSessionService`, notification/Bluetooth AVRCP controls, audio focus, auto-pause on headphone disconnect, loudness normalization (`LoudnessEnhancer`).
- **Native YouTube Engine (Pure Kotlin)**: Direct Innertube search, playlist import, chunked streaming (`YouTubeDataSource`) and offline `.m4a` downloads — zero `yt-dlp` / zero NDK binary dependencies.
- **Local Library**: `MediaStore.Audio.Media` + app offline downloads scanner.
- **Synced Lyrics**: LRCLIB synced `.lrc` lookup with local cache.
- **Playlists, Favorites & Listening Stats**: Persistent JSON store with 14-day listening chart & top tracks.
- **PC ↔ Android Cloud Sync**: 1:1 compatible with Music Player Windows via GitHub Gist (`music-player-sync.json`, CRDT `deviceDaily` merge, token encrypted in Android Keystore AES-256-GCM).
- **Dynamic Artwork Theme**: Dark glass UI with WCAG-contrast palette extraction from active cover art.

## Build & Install
Requires JDK 17 and Android SDK (API 35):

```powershell
cd android
.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon
adb install -r app\build\outputs\apk\debug\app-debug.apk
```
