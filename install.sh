#!/usr/bin/env bash
set -euo pipefail

# Music Player — Linux user-space installer (x86_64).
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/oniolivvs/music-player/main/install.sh | bash
#
# Environment variables:
#   MP_VERSION=vX.Y.Z   Pin a specific release tag instead of latest.
#   MP_PREFIX=~/.local  Installation prefix (default: $HOME/.local).
#   GITHUB_TOKEN=...    Optional token for GitHub API rate limits.

REPO="oniolivvs/music-player"
API="https://api.github.com/repos/${REPO}/releases"
PREFIX="${MP_PREFIX:-$HOME/.local}"

say() { printf '\033[1;35m::\033[0m %s\n' "$*"; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

need() {
  command -v "$1" >/dev/null 2>&1 || die "Required command '$1' not found."
}

need curl
need tar
if command -v sha256sum >/dev/null 2>&1; then
  SHA_CMD="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
  SHA_CMD="shasum -a 256"
else
  die "Neither sha256sum nor shasum found."
fi

ARCH="$(uname -m)"
if [[ "$ARCH" != "x86_64" ]]; then
  die "Prebuilt Linux archives currently target x86_64 (detected: ${ARCH}). Build from source with: bash ./linux/build-linux.sh"
fi

CURL_HDRS=(-H "Accept: application/vnd.github+json" -H "User-Agent: MusicPlayer-Installer")
if [[ -n "${GITHUB_TOKEN:-}" ]]; then
  CURL_HDRS+=(-H "Authorization: Bearer ${GITHUB_TOKEN}")
fi

if [[ -n "${MP_VERSION:-}" ]]; then
  REL_URL="${API}/tags/${MP_VERSION}"
else
  REL_URL="${API}/latest"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

say "Fetching release metadata..."
REL_JSON="$TMP_DIR/release.json"
curl -fsSL "${CURL_HDRS[@]}" "$REL_URL" -o "$REL_JSON" \
  || die "Cannot reach GitHub Releases API ($REL_URL)."

# Extract .tar.gz asset URL and optional .sha256 sidecar URL (POSIX/no jq required).
TAR_URL="$(grep -oE 'https://github\.com/[^"]+linux[^"]*\.tar\.gz' "$REL_JSON" | head -n1 || true)"
if [[ -z "$TAR_URL" ]]; then
  die "No Linux .tar.gz archive found in this release yet."
fi
SHA_URL="$(grep -oE 'https://github\.com/[^"]+linux[^"]*\.tar\.gz\.sha256' "$REL_JSON" | head -n1 || true)"
ASSET_NAME="$(basename "$TAR_URL")"

ARCHIVE="$TMP_DIR/$ASSET_NAME"
say "Downloading ${ASSET_NAME}..."
curl -fL --progress-bar "${CURL_HDRS[@]}" "$TAR_URL" -o "$ARCHIVE"

if [[ -n "$SHA_URL" ]]; then
  say "Verifying SHA-256 checksum..."
  EXPECTED="$(curl -fsSL "${CURL_HDRS[@]}" "$SHA_URL" | grep -oE '[0-9a-fA-F]{64}' | head -n1 | tr 'A-F' 'a-f' || true)"
  if [[ -n "$EXPECTED" ]]; then
    ACTUAL="$($SHA_CMD "$ARCHIVE" | awk '{print $1}' | tr 'A-F' 'a-f')"
    if [[ "$ACTUAL" != "$EXPECTED" ]]; then
      die "SHA-256 mismatch for ${ASSET_NAME}: expected ${EXPECTED}, got ${ACTUAL}"
    fi
    say "SHA-256 verified (${ACTUAL:0:12}...)."
  fi
fi

say "Extracting archive..."
STAGE="$TMP_DIR/stage"
mkdir -p "$STAGE"
tar -xzf "$ARCHIVE" -C "$STAGE"

BIN_SRC="$(find "$STAGE" -maxdepth 3 -type f -name 'music-player' | head -n1 || true)"
[[ -n "$BIN_SRC" ]] || die "Archive did not contain a 'music-player' binary."
ICON_SRC="$(find "$STAGE" -maxdepth 3 -type f -name 'icon.png' | head -n1 || true)"
DESKTOP_SRC="$(find "$STAGE" -maxdepth 3 -type f -name 'music-player.desktop' | head -n1 || true)"

mkdir -p \
  "$PREFIX/bin" \
  "$PREFIX/share/applications" \
  "$PREFIX/share/icons/hicolor/256x256/apps"

install -m 0755 "$BIN_SRC" "$PREFIX/bin/music-player"
if [[ -n "$ICON_SRC" ]]; then
  install -m 0644 "$ICON_SRC" "$PREFIX/share/icons/hicolor/256x256/apps/music-player.png"
fi
if [[ -n "$DESKTOP_SRC" ]]; then
  sed "s|^Exec=music-player|Exec=\"${PREFIX}/bin/music-player\"|" "$DESKTOP_SRC" \
    > "$PREFIX/share/applications/music-player.desktop"
  chmod 0644 "$PREFIX/share/applications/music-player.desktop"
fi

command -v update-desktop-database >/dev/null 2>&1 \
  && update-desktop-database "$PREFIX/share/applications" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 \
  && gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true

say "Installed Music Player to ${PREFIX}/bin/music-player"
case ":${PATH}:" in
  *":${PREFIX}/bin:"*) ;;
  *)
    say "Tip: add ${PREFIX}/bin to your PATH, or launch Music Player from your application menu."
    ;;
esac
