import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

const read = path => readFile(new URL(path, import.meta.url), "utf8");

// A synchronous Tauri command runs on the window's main thread: fs_exists on a
// sleeping hard disk froze the whole window ("Not responding") at startup.
test("file existence checks never run on the window thread", async () => {
  const lib = await read("../src-tauri/src/lib.rs");
  assert.match(lib, /#\[tauri::command\]\s*\nasync fn fs_exists\(path: String\) -> i32 \{\s*\n\s*tauri::async_runtime::spawn_blocking/);
});

// Minimized, WebView2 kept compositing every frame (more GPU than in the
// foreground): it must be hidden while the window is minimized.
test("the WebView stops rendering while the window is minimized", async () => {
  const lib = await read("../src-tauri/src/lib.rs");
  assert.match(lib, /pause_rendering_while_minimized\(app\);\s*\n\s*Ok\(\(\)\)/);
  assert.match(lib, /target\.is_minimized\(\)/);
  assert.match(lib, /webview\.controller\(\)\.SetIsVisible\(visible\)/);
});

// A hidden page gets its timers throttled (then one wake-up per minute after
// 5 min): the status poll that hands over to the next track must keep running.
test("hidden-page timer throttling is off and wry's defaults are kept", async () => {
  const conf = JSON.parse(await read("../src-tauri/tauri.conf.json"));
  const args = conf.app.windows[0].additionalBrowserArgs || "";
  for (const flag of ["--disable-background-timer-throttling", "--disable-renderer-backgrounding", "IntensiveWakeUpThrottling", "msWebOOUI", "msPdfOOUI", "msSmartScreenProtection"]) {
    assert.ok(args.includes(flag), `missing ${flag}`);
  }
});

// Each progress repaint re-composites the player: repaint only on a visible
// change and schedule the next wake-up instead of spinning at 60–165 Hz rAF.
test("the progress bar repaints only on a visible change", async () => {
  const main = await read("../src/main.js");
  assert.match(main, /step: width > 0 \? Math\.max\(0\.05, max \/ width\) : 0\.05/);
  assert.match(main, /Math\.abs\(p - _lastSeekVal\) >= step \|\| Math\.floor\(p\) !== Math\.floor\(_lastSeekVal\)/);
  assert.doesNotMatch(main, /if \(Math\.abs\(p - _lastSeekVal\) > 0\.05\) renderSeek\(p\);/);
  const progFn = main.match(/function startProgressLoop\(\) \{[\s\S]*?\n  \}/)?.[0] || "";
  assert.ok(progFn, "startProgressLoop not found");
  assert.doesNotMatch(progFn, /requestAnimationFrame/);
  assert.match(progFn, /setTimeout\(schedule, delay\)/);
});

test("playback polling and track notifications sleep with zero timers when idle", async () => {
  const main = await read("../src/main.js");
  assert.match(main, /function stopPolling\(\)[\s\S]*clearInterval\(_pollTimer\)/);
  assert.match(main, /function syncPolling\(\)[\s\S]*if \(!playing \|\| curIndex < 0\) \{ stopPolling\(\); return; \}/);
  assert.match(main, /const targetMs = document\.hidden \? 800 : 350;/);
  assert.match(main, /function scheduleTrackNotification[\s\S]*if \(!playing\) return;/);
});

test("cover and remote thumbnail caches enforce bounded byte budgets and JPEG compression", async () => {
  const [main, libRs, css] = await Promise.all([
    read("../src/main.js"),
    read("../src-tauri/src/library.rs"),
    read("../src/style.css"),
  ]);
  assert.match(main, /const COVER_CACHE_MAX = 160;[\s\S]*const COVER_CACHE_BYTES = 16 \* 1024 \* 1024;/);
  assert.match(main, /const THUMB_CACHE_MAX = 200;[\s\S]*const THUMB_CACHE_BYTES = 12 \* 1024 \* 1024;/);
  assert.match(libRs, /static COVER_CACHE: OnceLock<Mutex<Vec<\(String, String\)>>>/);
  assert.match(libRs, /const COVER_MAX_DIM: u32 = 720;/);
  assert.match(libRs, /const NET_IMG_CACHE_BUDGET: usize = 16 \* 1024 \* 1024;/);
  assert.match(libRs, /JpegEncoder::new_with_quality\(&mut output, 85\)/);
  assert.doesNotMatch(css, /will-change:\s*filter/);
  assert.match(css, /body\.win-blur \.ov-copy[\s\S]*backdrop-filter:\s*none/);
  assert.doesNotMatch(css, /body\.has-bg select\.sel\s*\{[^}]*backdrop-filter:\s*blur/s);
});

test("Windows manifest, SHA-256 verification and Smart App Control guards are wired", async () => {
  const [manifest, buildRs, otaRs, libRs, ytRs, installPs1] = await Promise.all([
    read("../src-tauri/app.manifest"),
    read("../src-tauri/build.rs"),
    read("../src-tauri/src/ota.rs"),
    read("../src-tauri/src/lib.rs"),
    read("../src-tauri/src/youtube.rs"),
    read("../install.ps1"),
  ]);
  assert.match(manifest, /level="asInvoker"/);
  assert.match(manifest, /Microsoft\.Windows\.Common-Controls/);
  assert.match(manifest, /\{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a\}/);
  assert.match(manifest, /PerMonitorV2/);
  assert.match(manifest, /longPathAware/);
  assert.match(buildRs, /WindowsAttributes::new\(\)[\s\S]*\.app_manifest\(include_str!\("app\.manifest"\)\)/);
  assert.match(otaRs, /sha256:\s*Option<HashMap<String, String>>/);
  assert.match(libRs, /tauri::WindowEvent::Destroyed/);
  assert.match(ytRs, /fn verify_file_sha256/);
  assert.match(ytRs, /fn prefer_native_windows/);
  assert.match(ytRs, /4551 \| 1260/);
  assert.match(installPs1, /MP_INSTALL_TOOLS/);
  assert.match(installPs1, /function Assert-AssetSha256/);
  assert.doesNotMatch(installPs1, /SetEnvironmentVariable\('PATH'/);
});
