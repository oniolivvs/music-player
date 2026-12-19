# Music Player for Linux

Native pure-Rust desktop build (**egui + glow + rodio**, zero Electron/WebView) sharing the exact same codebase (`native/` + `src-tauri/src/`) as the Windows release so both platforms stay 100% feature-identical.

## Quick install (all Linux distros, x86_64)

```bash
curl -fsSL https://raw.githubusercontent.com/oniolivvs/music-player/main/install.sh | bash
```

Installs the binary to `~/.local/bin/music-player`, app icon, and desktop launcher (`~/.local/share/applications/music-player.desktop`) with SHA-256 verification.

Optional environment variables:
- `MP_VERSION=v0.24.8` — install a pinned release tag
- `MP_PREFIX=/custom/prefix` — install outside `~/.local`

## Debian / Ubuntu (`.deb`)

Download `MusicPlayer_<version>_amd64.deb` from [GitHub Releases](https://github.com/oniolivvs/music-player/releases) and run:

```bash
sudo apt install ./MusicPlayer_*_amd64.deb
```

## Native Linux integration

- **Media controls**: D-Bus MPRIS2 (`org.mpris.MediaPlayer2.musicplayer`) — works with GNOME, KDE Plasma, Hyprland, Sway, `playerctl`, and Bluetooth headset keys.
- **Display**: native X11 and Wayland (`eframe` glow OpenGL 2.0+).
- **Audio**: native ALSA / PipeWire / PulseAudio via `rodio` + `cpal`.
- **Notifications**: `notify-send` (`libnotify`).
- **GitHub Sync secret storage**: freedesktop Secret Service (`secret-tool` → GNOME Keyring / KWallet) with `0600` file fallback.
- **Autostart**: XDG autostart (`~/.config/autostart/music-player.desktop`).
- **Discord Rich Presence**: native Unix socket IPC (standard Discord, Flatpak Discord/Vesktop, Snap).
- **Config & data**: `~/.config/com.oniolivvs.musicplayer/` and `~/.cache/com.oniolivvs.musicplayer/`.
- **Optional media tools**: built-in Rust YouTube engine works out of the box; `yt-dlp` and static `ffmpeg`/`ffprobe` can be auto-installed into `~/.local/bin` from Settings → Dependencies.

## Build from source

### Debian / Ubuntu
```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config \
  libasound2-dev libdbus-1-dev libgtk-3-dev \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libwayland-dev fonts-noto-cjk
```

### Fedora
```bash
sudo dnf install -y gcc pkg-config alsa-lib-devel dbus-devel gtk3-devel \
  libxcb-devel libxkbcommon-devel wayland-devel google-noto-sans-cjk-fonts
```

### Arch Linux
```bash
sudo pacman -S --needed base-devel pkgconf alsa-lib dbus gtk3 \
  libxcb libxkbcommon wayland noto-fonts-cjk
```

### Compile & package
```bash
bash ./linux/build-linux.sh
```
Artifacts are written to `native/target/release/`:
- `MusicPlayer_<version>_linux_x86_64.tar.gz` (+ `.sha256`)
- `MusicPlayer_<version>_amd64.deb` (+ `.sha256`, when `dpkg-deb` is available)
