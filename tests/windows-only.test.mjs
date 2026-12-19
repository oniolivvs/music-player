import test from "node:test";
import assert from "node:assert/strict";
import { access, readFile } from "node:fs/promises";

const root = new URL("../", import.meta.url);
const read = path => readFile(new URL(path, root), "utf8");

test("tri-platform release, CI, and legacy Tauri guardrails stay aligned", async () => {
  const [ota, tauri, capability, tauriCargo, tauriCore, nativeCargo, nativeMain, release, ci, androidGradle, linuxBuild, linuxDesktop, installSh] = await Promise.all([
    read("ota.json"),
    read("src-tauri/tauri.conf.json"),
    read("src-tauri/capabilities/desktop.json"),
    read("src-tauri/Cargo.toml"),
    read("src-tauri/src/lib.rs"),
    read("native/Cargo.toml"),
    read("native/src/main.rs"),
    read(".github/workflows/release.yml"),
    read(".github/workflows/ci-platforms.yml"),
    read("android/app/build.gradle.kts"),
    read("linux/build-linux.sh"),
    read("linux/music-player.desktop"),
    read("install.sh"),
  ]);

  // Legacy Tauri wrapper & OTA stay Windows-only (zero broken Tauri Android baggage).
  assert.deepEqual(JSON.parse(ota).platforms, ["windows"]);
  assert.deepEqual(JSON.parse(tauri).bundle.targets, ["nsis"]);
  assert.deepEqual(JSON.parse(capability).platforms, ["windows"]);
  assert.doesNotMatch(tauriCargo, /target_os = "android"|all\(unix/);
  assert.match(tauriCore, /compile_error!\("Music Player is supported on Windows only\."\)/);
  await assert.rejects(access(new URL(".github/workflows/android.yml", root)));
  await assert.rejects(access(new URL(".github/android/debug.keystore", root)));

  // Pure native desktop (`native/`) targets both Windows and Linux from one codebase.
  assert.match(nativeCargo, /\[target\.'cfg\(target_os = "linux"\)'\.dependencies\]/);
  assert.match(nativeCargo, /features = \["x11", "wayland"\]/);
  assert.match(nativeMain, /target_os = "windows".*target_os = "linux"/);

  // Release workflow builds Windows + Linux + Android into ONE unified release; CI validates all 3.
  assert.match(release, /runs-on: windows-latest/);
  assert.match(release, /runs-on: ubuntu-latest/);
  assert.match(release, /linux\/build-linux\.sh/);
  assert.match(release, /build-android:/);
  assert.match(release, /MusicPlayer_\$\{VERSION\}_android\.apk/);
  assert.match(release, /needs:\s*\[build-windows,\s*build-linux,\s*build-android\]/);
  assert.match(ci, /runs-on: windows-latest/);
  assert.match(ci, /runs-on: ubuntu-latest/);
  assert.match(ci, /gradlew testDebugUnitTest assembleDebug/);

  // Linux packaging & installer stay LF-only (no CRLF breaking bash on Linux).
  assert.doesNotMatch(linuxBuild, /\r\n/);
  assert.doesNotMatch(installSh, /\r\n/);
  assert.match(linuxDesktop, /StartupWMClass=com\.oniolivvs\.musicplayer/);

  // Version parity: native Cargo.toml and Android Gradle share the same X.Y.Z base version.
  const nativeVer = nativeCargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  const androidVer = androidGradle.match(/versionName\s*=\s*"([^"]+)"/)?.[1];
  assert.ok(nativeVer && androidVer, "native and Android versions must be defined");
  assert.equal(
    androidVer.split("-")[0],
    nativeVer,
    `Android base version (${androidVer}) must match native desktop version (${nativeVer})`,
  );
});
