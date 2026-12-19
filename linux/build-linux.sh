#!/usr/bin/env bash
set -euo pipefail

# Build and package the native Linux release of Music Player:
#   - MusicPlayer_<version>_linux_x86_64.tar.gz (+ .sha256)
#   - MusicPlayer_<version>_amd64.deb (+ .sha256)  [when dpkg-deb is installed]
#
# Uses the exact same native Rust codebase (`native/` + `src-tauri/src/`) as
# Windows so Linux and Windows stay 100% feature-identical on every release.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)"/\1/p' native/Cargo.toml | head -n1)"
if [[ -z "$VERSION" ]]; then
  echo "error: cannot read version from native/Cargo.toml" >&2
  exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64)  TAR_ARCH="x86_64";  DEB_ARCH="amd64" ;;
  aarch64) TAR_ARCH="aarch64"; DEB_ARCH="arm64" ;;
  *)       TAR_ARCH="$ARCH";   DEB_ARCH="$ARCH" ;;
esac

OUT_DIR="${OUT_DIR:-$ROOT_DIR/native/target/release}"
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"

echo ":: Building Music Player v${VERSION} for Linux (${TAR_ARCH})..."
RUSTFLAGS_REMAP=(
  "--remap-path-prefix=${HOME}=~"
  "--remap-path-prefix=${CARGO_HOME_DIR}=cargo"
  "--remap-path-prefix=${ROOT_DIR}=music-player"
)
export CARGO_ENCODED_RUSTFLAGS="$(IFS=$'\x1f'; echo "${RUSTFLAGS_REMAP[*]}")"

if [[ "${SKIP_TESTS:-0}" != "1" ]]; then
  echo ":: Running Rust release unit tests..."
  cargo test --release --manifest-path native/Cargo.toml
fi

echo ":: Compiling release binary..."
cargo build --release --manifest-path native/Cargo.toml

BIN_PATH="$ROOT_DIR/native/target/release/music-player"
ICON_PATH="$ROOT_DIR/native/assets/window-icon.png"
DESKTOP_PATH="$ROOT_DIR/linux/music-player.desktop"

if [[ ! -x "$BIN_PATH" ]]; then
  echo "error: compiled binary missing at $BIN_PATH" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

# --- 1. Portable tarball (.tar.gz) ---
TAR_ROOT="MusicPlayer_${VERSION}_linux_${TAR_ARCH}"
TAR_STAGE="$WORK_DIR/$TAR_ROOT"
mkdir -p "$TAR_STAGE"
install -m 0755 "$BIN_PATH" "$TAR_STAGE/music-player"
install -m 0644 "$ICON_PATH" "$TAR_STAGE/icon.png"
install -m 0644 "$DESKTOP_PATH" "$TAR_STAGE/music-player.desktop"

cat > "$TAR_STAGE/install-local.sh" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${MP_PREFIX:-$HOME/.local}"
mkdir -p "$PREFIX/bin" "$PREFIX/share/applications" "$PREFIX/share/icons/hicolor/256x256/apps"
install -m 0755 "$SRC/music-player" "$PREFIX/bin/music-player"
install -m 0644 "$SRC/icon.png" "$PREFIX/share/icons/hicolor/256x256/apps/music-player.png"
sed "s|^Exec=music-player|Exec=\"$PREFIX/bin/music-player\"|" "$SRC/music-player.desktop" \
  > "$PREFIX/share/applications/music-player.desktop"
chmod 0644 "$PREFIX/share/applications/music-player.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$PREFIX/share/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
echo "Installed Music Player into $PREFIX/bin/music-player"
EOF
chmod 0755 "$TAR_STAGE/install-local.sh"

TAR_FILE="$OUT_DIR/${TAR_ROOT}.tar.gz"
tar -czf "$TAR_FILE" -C "$WORK_DIR" "$TAR_ROOT"
(cd "$OUT_DIR" && sha256sum "$(basename "$TAR_FILE")" > "$(basename "$TAR_FILE").sha256")
echo ":: Created $TAR_FILE"

# --- 2. Debian/Ubuntu package (.deb) ---
if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_NAME="MusicPlayer_${VERSION}_${DEB_ARCH}.deb"
  DEB_STAGE="$WORK_DIR/deb-pkg"
  mkdir -p \
    "$DEB_STAGE/DEBIAN" \
    "$DEB_STAGE/usr/bin" \
    "$DEB_STAGE/usr/share/applications" \
    "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps" \
    "$DEB_STAGE/usr/share/pixmaps"

  install -m 0755 "$BIN_PATH" "$DEB_STAGE/usr/bin/music-player"
  install -m 0644 "$DESKTOP_PATH" "$DEB_STAGE/usr/share/applications/music-player.desktop"
  install -m 0644 "$ICON_PATH" "$DEB_STAGE/usr/share/icons/hicolor/256x256/apps/music-player.png"
  install -m 0644 "$ICON_PATH" "$DEB_STAGE/usr/share/pixmaps/music-player.png"

  INSTALLED_KB="$(du -sk "$DEB_STAGE/usr" | awk '{print $1}')"
  cat > "$DEB_STAGE/DEBIAN/control" << EOF
Package: music-player
Version: ${VERSION}
Section: sound
Priority: optional
Architecture: ${DEB_ARCH}
Installed-Size: ${INSTALLED_KB}
Depends: libc6, libasound2 | libasound2t64, libdbus-1-3, libgl1, libegl1, libgtk-3-0 | libgtk-3-0t64, libx11-6, libwayland-client0, libxkbcommon0
Recommends: ffmpeg, libnotify-bin, libsecret-tools, xdg-utils
Maintainer: Music Player <noreply@github.com>
Homepage: https://github.com/oniolivvs/music-player
Description: Native local-first desktop music player
 Fast pure-Rust music player (egui + glow) with local library management,
 playlists, synced lyrics, YouTube streaming/downloads, MPRIS2 media controls,
 Discord Rich Presence, and conflict-free Cloud & GitHub Gist sync.
EOF

  cat > "$DEB_STAGE/DEBIAN/postinst" << 'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
exit 0
EOF
  chmod 0755 "$DEB_STAGE/DEBIAN/postinst"

  DEB_FILE="$OUT_DIR/$DEB_NAME"
  dpkg-deb --root-owner-group --build "$DEB_STAGE" "$DEB_FILE" >/dev/null
  (cd "$OUT_DIR" && sha256sum "$DEB_NAME" > "${DEB_NAME}.sha256")
  echo ":: Created $DEB_FILE"
else
  echo ":: dpkg-deb not found — skipping .deb build (tar.gz created)."
fi

echo ":: Done."
