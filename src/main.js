// Frontend controller. Native Rust core over Tauri IPC: gapless engine, wall-clock
// progress, persisted library + sources + playlists + settings, Spotify-style
// selection + context menu, desktop notifications + optional Discord Rich Presence.

import * as PL from "./playlists.js";
import * as SETTINGS from "./settings.js";
import { storeLoad, storeLoadStrict, storeSave, storeSaveQuietly } from "./store.js";
import { createDiagnostics } from "./diagnostics.mjs";
import { paletteFromPixels, cssVarsForPalette, artworkBackgroundStyle, artworkBlurPx, artworkDimensionsAreUsable, artworkSourceCandidates, resolveArtworkSource, trimArtworkPaletteCache, artworkZoomForViewport, createArtworkThemeState, createSharedArtworkPreparation, createPlaybackArtworkGate } from "./artwork-theme.mjs";
import { clampVolumePercent, volumeGainFromPercent } from "./player-controls.mjs";
import { buildShuffleOrder, pickLibraryContinuation, shuffleSignature, uniqueQueuePaths } from "./shuffle.mjs";
import { disableOrphanedFollows } from "./follow-reconciliation.mjs";
import { bindLibraryActions, buildLibraryActions, createRelinker, renderLibraryActions } from "./library-actions.mjs";
import { backupSummary, createBackup, parseBackup } from "./data-transfer.mjs";
import { normalizeSingleVideoUrl, singleTrackFromResult } from "./import-policy.mjs";
import { mergeMusicListPaths, parseMusicList, youtubeThumbnailFor } from "./music-list.mjs";
import { activeLyricIndex, parseTimedLyrics, plainLyricsLines } from "./lyrics.mjs";
import { pickAlternativeSource } from "./alternative-source.mjs";
import { isBrowserShortcut } from "./ui-controls.mjs";
import {
  buildCleanupActionLayout,
  buildCleanupSummary,
  chooseDuplicatePlan,
  collectBlockedPaths,
  clearSuccessfulBlockKeys,
  createGenerationGuard,
  dedupePlaylistPaths,
  duplicateConfirmationResults,
  persistLatestGeneration,
  persistInOrder,
  queueSignature,
  removeQueuePaths,
  rewriteQueuePaths,
  rewritePaths,
  runPlaybackTransition,
} from "./cleanup.mjs";

// Signals to the index.html OTA bootstrap that this frontend loaded — its
// watchdog rolls back to the embedded build if this never runs (broken OTA).
window.__MP_BOOTED__ = true;

const T = window.__TAURI__;
const IS_NATIVE = !!(T && T.core && typeof T.core.invoke === "function");
const IS_ANDROID = IS_NATIVE && /android/i.test(navigator.userAgent);

// Must match ota.json "version" — bump both together on every OTA release.
// raw.githubusercontent edge-caches files ~5 min, so ota_apply can pair a fresh
// manifest with STALE module files: the app then reports the new version while
// running old code (and "check update" says up-to-date forever — exactly the
// "covers still broken after updating" trap). Detect the mismatch and re-apply
// from scratch, once per version, so a mixed bundle always heals itself.
const SRC_VERSION = "0.22.167";
// style.css carries a "MP_CSS <version>" marker: modules and css are fetched
// separately by ota_apply, so the CSS alone can be a stale cached copy (the
// version-const check above can't see that).
const _otaCss = document.getElementById("otaCss");
const _cssStale = !!_otaCss && _otaCss.textContent.indexOf("MP_CSS " + SRC_VERSION) < 0;
if (IS_NATIVE && window.__MP_OTA__ && (window.__MP_OTA__ !== SRC_VERSION || _cssStale)) {
  console.warn("[css] stale OTA CSS detected, forcing refresh", { ota: window.__MP_OTA__, src: SRC_VERSION, stale: _cssStale });
  const k = "mpOtaHealed:" + window.__MP_OTA__ + ":" + SRC_VERSION;
  if (!sessionStorage.getItem(k)) {
    sessionStorage.setItem(k, "1");
    T.core.invoke("ota_rollback")
      .then(() => T.core.invoke("ota_apply"))
      // Reload ONLY on success: downloading can fail (offline, 404, mixed CDN
      // bundle) and reloading on a half-applied ota/ was THE reason the CSS
      // vanished ~10s in — the app kept rebooting into a broken state. On
      // failure we stay on the embedded build instead of chasing the loop.
      .then(ok => { if (ok) location.reload(); })
      .catch(() => {});
  }
}
// On a touch device a single tap should PLAY the row (like every mobile music
// app) — the desktop "click selects, double-click plays" model makes a tap only
// select, so users double-tap, the second tap lands on a neighbouring row, and
// the wrong ("random") track plays with no obvious way to change it.
const IS_TOUCH = IS_ANDROID || !!(window.matchMedia && matchMedia("(pointer: coarse)").matches);
const ANDROID_MUSIC_DIR = "/storage/emulated/0/Music";
function platformName() {
  if (IS_ANDROID) return "Android";
  const p = (navigator.userAgentData?.platform || navigator.platform || navigator.userAgent).toLowerCase();
  if (/win/.test(p)) return "Windows";
  if (/mac/.test(p)) return "macOS";
  if (/linux/.test(p)) return "Linux";
  return "Desktop";
}

const MOCK_TRACKS = [
  { path: "/demo/a.flac", title: "Aurora", artist: "Kioku", album: "Night Drive", duration_secs: 214, gain: 1 },
  { path: "/demo/b.mp3",  title: "Low Tide", artist: "Kioku", album: "Night Drive", duration_secs: 187, gain: 1 },
  { path: "/demo/c.opus", title: "Paper Planes", artist: "Halcyon", album: "Kites", duration_secs: 243, gain: 1 },
];

async function invoke(cmd, args) {
  if (IS_NATIVE) return T.core.invoke(cmd, args);
  if (cmd === "scan") return MOCK_TRACKS;
  if (cmd === "status") return { queued: 0, finished: false, position: 0, epoch: 0 };
  if (cmd === "scan_diff") return { new_tracks: [], present: MOCK_TRACKS.map(t => t.path) };
  if (cmd === "play") return 0;
  return null;
}

const diagnostics = createDiagnostics({
  nativeInvoke: IS_NATIVE ? (cmd, args) => T.core.invoke(cmd, args) : undefined,
  consoleRef: console,
  eventTarget: window,
});
diagnostics.start();
let _themeApplySeq = 0;

// ─── State ───
let library = [];
let folders = [];
let view = [];
let queue = [];
const cleanupPlaybackGeneration = createGenerationGuard();
let curIndex = -1, preIndex = -1;
let expectedQueued = 0, queueSettled = false;
let curEpoch = 0; // tags the current sink; stale status polls are ignored
const _playbackArtworkGate = createPlaybackArtworkGate();
let playing = false, shuffle = false, normalize = true;
// Restored-from-last-session state: the track is shown paused at _resumePos but
// the engine hasn't started it yet — the first Play hard-starts it and seeks.
let _needsStart = false, _resumePos = 0;
let repeatMode = "off"; // off | all | one
let history = [];
let seeking = false;
const selected = new Set();
let anchorIdx = -1;
let active = { type: "library", id: "" }; // current view for highlighting

const $ = (s) => document.querySelector(s);
const S = () => SETTINGS.getSettings();

// ─── UI icons (inline SVG shapes — no emoji in the chrome) ───
const IC = {
  headphones: `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14v-2a8 8 0 0 1 16 0v2"/><rect x="3" y="14" width="4" height="6" rx="1.5"/><rect x="17" y="14" width="4" height="6" rx="1.5"/></svg>`,
  disc: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5" fill="currentColor" stroke="none"/></svg>`,
  folder: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>`,
  note: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>`,
  globe: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18"/></svg>`,
  search: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>`,
  gear: `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M12 2v3m0 14v3M4.9 4.9l2.1 2.1m10 10 2.1 2.1M2 12h3m14 0h3M4.9 19.1l2.1-2.1m10-10 2.1-2.1"/></svg>`,
  clock: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>`,
  plus: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>`,
  dl: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m0 0 4-4m-4 4-4-4"/><path d="M4 21h16"/></svg>`,
  pin: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 3h6l1 7 2 2H6l2-2z"/></svg>`,
  pencil: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5z"/></svg>`,
  check: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="m4 12 5 5L20 6"/></svg>`,
  slash: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M5.6 5.6l12.8 12.8"/></svg>`,
  alert: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v9"/><circle cx="12" cy="18" r="1.2" fill="currentColor" stroke="none"/></svg>`,
  filter: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 6h16M7 12h10M10 18h4"/></svg>`,
  link: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 15l6-6"/><path d="M11 6l1-1a4 4 0 0 1 6 6l-1 1"/><path d="M13 18l-1 1a4 4 0 0 1-6-6l1-1"/></svg>`,
  image: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.5"/><path d="m4 17 5-5 4 4 3-3 4 4"/></svg>`,
  eye: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/></svg>`,
  upload: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 21V9m0 0 4 4m-4-4-4 4"/><path d="M4 3h16"/></svg>`,
  play: `<svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>`,
  list: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/></svg>`,
  refresh: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/></svg>`,
  // Referenced by the "For you" rail since it was introduced, but never defined
  // here — so it silently fell back to a raw ✨ emoji that matched none of the
  // other icons.
  sparkle: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9z"/><path d="M18 15l.8 2.2L21 18l-2.2.8L18 21l-.8-2.2L15 18l2.2-.8z"/></svg>`,
  x: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>`,
  minus: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M5 12h14"/></svg>`,
  trash: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2m2 0v12a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V7"/></svg>`,
  repeat: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>`,
  save: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m0 0 4-4m-4 4-4-4"/><path d="M4 21h16"/></svg>`,
  radio: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="2.5" fill="currentColor" stroke="none"/><path d="M7 8a6 6 0 0 0 0 8M17 8a6 6 0 0 1 0 8M4.5 5a10 10 0 0 0 0 14M19.5 5a10 10 0 0 1 0 14"/></svg>`,
  music: `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>`,
  // Storage state. These two carry a fixed meaning across the whole app —
  // cloud = streamed, drive = on disk — so the same glyph always says the same
  // thing wherever it appears.
  cloud: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17.5 19a4.5 4.5 0 0 0 .5-8.97 6 6 0 0 0-11.66-1.5A4 4 0 0 0 6.5 19z"/></svg>`,
  drive: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.01M7 16.5h.01"/></svg>`,
  cloudOff: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17.5 19a4.5 4.5 0 0 0 .5-8.97 6 6 0 0 0-9-4.2"/><path d="M6.9 8.5A4 4 0 0 0 6.5 19h8"/><path d="m2 2 20 20"/></svg>`,
  stop: `<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>`,
  chart: `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/></svg>`,
  user: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></svg>`,
  wifi: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M2 8.5a16 16 0 0 1 20 0"/><path d="M5 12.5a11 11 0 0 1 14 0"/><path d="M8.5 16a6 6 0 0 1 7 0"/><circle cx="12" cy="19.5" r="1" fill="currentColor"/></svg>`,
  power: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 3v9"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/></svg>`,
  arrowL: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>`,
  arrowR: `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>`,
  grid: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>`,
  rows: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/></svg>`,
  undo: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7v6h6"/><path d="M3.5 13a9 9 0 1 0 2.1-6.4L3 9"/></svg>`,
  menu: `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7h16M4 12h16M4 17h16"/></svg>`,
  dots: `<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><circle cx="5" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="19" cy="12" r="1.7"/></svg>`,
};
function hydrateIcons(root = document) {
  root.querySelectorAll("[data-ic]").forEach(el => { el.innerHTML = IC[el.dataset.ic] || ""; });
}
// Inline an SVG icon inside a button/menu label (aligned via .bic).
function ic(svg) { return `<span class="bic">${svg}</span>`; }

// ─── Player control icons (inline SVG, colored via currentColor) ───
const ICON_PLAY = `<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>`;
const ICON_PAUSE = `<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><path d="M7 5h4v14H7zM13 5h4v14h-4z"/></svg>`;
const ICON_REPEAT = `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>`;
function setPlayIcon(on) { $("#playBtn").innerHTML = on ? ICON_PAUSE : ICON_PLAY; }
function updateShuffleBtn() {
  const b = $("#shuffleBtn");
  b.classList.toggle("active", shuffle);
  b.setAttribute("aria-pressed", String(shuffle));
  b.title = `Shuffle: ${shuffle ? "on" : "off"}`;
  b.setAttribute("aria-label", b.title);
}
function updateRepeatBtn() {
  const b = $("#repeatBtn");
  b.classList.toggle("active", repeatMode !== "off");
  b.setAttribute("aria-pressed", String(repeatMode !== "off"));
  b.dataset.mode = repeatMode;
  b.title = `Repeat: ${repeatMode}`;
  b.setAttribute("aria-label", b.title);
  b.innerHTML = ICON_REPEAT + (repeatMode === "one" ? `<span class="rep-one">1</span>` : "");
}

// ─── Wall clock ───
const clock = { origin: 0, pausedAt: null };
function wallStart(atSec = 0) { clock.origin = performance.now() - atSec * 1000; clock.pausedAt = null; }
function wallPause() { if (clock.pausedAt === null) clock.pausedAt = performance.now(); }
function wallResume() { if (clock.pausedAt !== null) { clock.origin += performance.now() - clock.pausedAt; clock.pausedAt = null; } }
function wallSeek(sec) { clock.origin = performance.now() - sec * 1000; if (clock.pausedAt !== null) clock.pausedAt = performance.now(); }
function wallPos() { const now = clock.pausedAt !== null ? clock.pausedAt : performance.now(); return Math.max(0, (now - clock.origin) / 1000); }

// ─── helpers ───
function esc(s) { return String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c])); }
function fmtDur(s) { s = Math.max(0, Math.floor(s || 0)); const m = Math.floor(s / 60), x = String(s % 60).padStart(2, "0"); return `${m}:${x}`; }
// Split on BOTH separators: the Rust side hands back native paths, so on Windows
// these used to see no "/" at all — baseName returned the whole "D:\...\x.mp3"
// as a display name, and dirOf's old inline form (slice to lastIndexOf("/") = -1)
// silently produced "the full path minus its last character". The post-download
// rescanFolder(dir) therefore scanned a directory that does not exist, which is
// why downloaded tracks never picked up their real tags on Windows.
function baseName(p) { return String(p || "").split(/[\\/]/).filter(Boolean).pop() || p; }
function dirOf(p) {
  const s = String(p || "");
  const i = Math.max(s.lastIndexOf("/"), s.lastIndexOf("\\"));
  return i > 0 ? s.slice(0, i) : "";
}
function normalizeSourcePath(p) {
  let out = String(p || "").trim().replace(/\\/g, "/");
  if (out.startsWith("//?/UNC/")) out = "//" + out.slice(8);
  else if (out.startsWith("//?/")) out = out.slice(4);
  out = out.replace(/\/+$/, "");
  return /^([a-z]:\/|\/\/)/i.test(out) ? out.toLowerCase() : out;
}
function samePath(a, b) {
  const na = normalizeSourcePath(a), nb = normalizeSourcePath(b);
  return !!na && na === nb;
}
function inFolder(t, f) {
  // Normalize \ → /, strip Windows \\?\ prefixes, and compare case-insensitively
  // on Windows drive/UNC paths so D:\Music and d:\music always match.
  const tp = normalizeSourcePath(t?.path), fp = normalizeSourcePath(f);
  return !!fp && (tp === fp || tp.startsWith(fp + "/"));
}
function trackByPath(p) {
  if (!p) return null;
  const local = localFileFor(p);
  if (local) {
    const t = library.find(x => x.path === local);
    if (t) return t;
  }
  return library.find(t => t.path === p) || onlineIndex.get(p) || view.find(t => t.path === p) || null;
}
function gainFor(t) { if (!normalize) return 1.0; const g = t && Number(t.gain); return Number.isFinite(g) && g > 0 ? g : 1.0; }
function artColor(s) { let h = 0; for (const c of String(s || "?")) h = (h * 31 + c.charCodeAt(0)) >>> 0; return `hsl(${h % 360} 42% 40%)`; }
function artInitial(t) { const s = (t.album || t.title || "?").trim(); return (s[0] || "♪").toUpperCase(); }

// ─── Album art (embedded cover, deduped per album, lazily fetched) ───
const coverCache = new Map(); // albumKey -> dataURL | "" (none/pending)
function albumKey(t) { return `${t.artist}|||${t.album}`; }
// YouTube publishes several stills per video. The one stored on a track is
// whatever the search result carried — usually hqdefault with sqp cropping
// parameters, which decodes to 336×188. That is fine for a card in a grid and
// far too small for the Now-playing panel, where it is painted at ~290px wide
// and, after the padding is cropped away, blown up from under 190px of real
// picture. maxresdefault is 1280×720 when the uploader provided it.
//
// Only the big artwork asks for these. A results grid would pay one extra 404
// per card for sizes that often do not exist; a single panel pays it once.
const YT_STILLS = ["maxresdefault", "sddefault", "hqdefault"];
function ytStills(url) {
  const m = String(url).match(/i\.ytimg\.com\/vi(?:_webp)?\/([\w-]{11})\//);
  if (!m) return [url];
  // The original stays last: it is known to exist, whatever the others do.
  return [...YT_STILLS.map(s => `https://i.ytimg.com/vi/${m[1]}/${s}.jpg`), url];
}

/**
 * Load the first still in `list` that really exists, then hand it to `done`.
 * A missing size does not always 404 — YouTube may answer 200 with a 120×90
 * grey placeholder — so a candidate is only accepted once it is bigger than
 * that. `token` guards against a track change mid-flight.
 */
function pickStill(list, token, alive, done) {
  let i = 0;
  const tryNext = () => {
    if (!alive(token)) return;
    if (i >= list.length) return;
    const url = list[i++];
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (!alive(token)) return;
      if (img.naturalWidth > 140 && img.naturalHeight > 100) done(url, img);
      else tryNext();
    };
    img.onerror = tryNext;
    img.src = url;
  };
  tryNext();
}

function paintArtImage(el, url) {
  if (el.classList.contains("ov-art")) {
    el.style.backgroundImage = "";
    el.style.setProperty("--ov-art-image", `url("${url}")`);
    return;
  }
  el.style.backgroundImage = `url("${url}")`;
}

function setArtImg(el, url, artworkToken = el?.dataset?.playbackArtworkToken) {
  if (el.id === "npArt" && artworkToken && !_playbackArtworkGate.isCurrent(artworkToken)) return;
  if (el.id === "npArt") setCurrentArtwork(url, artworkToken);
  el.style.background = ""; el.textContent = ""; el.classList.add("has-cover");
  // The Now-playing panel is the one place a bigger still is worth fetching.
  if (!IS_ANDROID && el.classList.contains("ov-art") && /^https?:\/\//.test(url)) {
    const list = ytStills(url);
    if (list.length > 1) {
      el.dataset.artWanted = url;
      paintArtImage(el, url);                        // show something immediately
      fitArtRatio(el, url);
      pickStill(list, url, t => el.dataset.artWanted === t, (best, img) => {
        if (best === url) return;                   // already showing it
        paintArtImage(el, best);
        // The probe already holds the decoded image; measure that one, since a
        // larger still can carry different padding from the cropped variant.
        fitArtRatio(el, best, img);
      });
      return;
    }
  }
  // Android WebView won't load network images → proxy them to a data: URL.
  if (IS_ANDROID && /^https?:\/\//.test(url)) {
    el.dataset.proxied = url;
    // Probe the data: URL, not the https one — the WebView that refuses to
    // paint a network image will not decode it for measurement either.
    netThumb(url).then(d => {
      if (el.dataset.proxied !== url) return;
      paintArtImage(el, d);
      fitArtRatio(el, d);
    }).catch(() => {});
  } else {
    paintArtImage(el, url);
  }
  if (!(IS_ANDROID && /^https?:\/\//.test(url))) fitArtRatio(el, url);
}

// ─── Covers keep their own shape ───
// A cover box used to be a shape the layout picked — square for Now playing, 4:3
// for the playlist thumbs, 76×76 for the header icon — and the image was bent
// into it. `contain` paid for the mismatch in bars, `cover` paid for it by
// cropping. Neither is right when the app already knows what shape the image is.
//
// So: measure the image, give the box that exact ratio, and fill it with
// `cover`. Once the two agree there is nothing to crop and nothing to pad —
// which is the point, because a frame around the artwork has no correct colour.
// `contain` would leave one whatever value it drew, and sub-pixel rounding put a
// hairline there even when the ratio matched.
//
// The clamp is wide enough that essentially every real cover falls inside it and
// is shown whole; it exists only so one pathological asset cannot stretch a
// panel into a strip. Outside it the image is cropped rather than framed —
// losing a sliver of an extreme picture beats putting a border on every normal
// one. FIT_EXEMPT keeps uniform grids uniform: a results grid of ragged card
// heights is worse than a consistent 16:9 crop.
const _artRatio = new Map();                       // url -> clamped ratio
const RATIO_MIN = 0.55, RATIO_MAX = 2.4;
const FIT_EXEMPT = ["yc-thumb", "art", "np-art", "ov-art", "dl-cover", "pl-cover", "vh-icon"];

/**
 * @param {Element} el
 * @param {string} url
 * @param {HTMLImageElement} [ready] an already-decoded, CORS-clean copy — the
 *   still picker holds one, and re-fetching it just to measure would be waste.
 */
function fitArtRatio(el, url, ready) {
  // Without aspect-ratio support the CSS falls back to a fixed height; there is
  // nothing to drive there, and forcing height:auto would collapse the box.
  if (!window.CSS?.supports?.("aspect-ratio: 1")) return;
  if (FIT_EXEMPT.some(c => el.classList.contains(c))) return;
  el.dataset.artUrl = url;
  if (_artRatio.has(url)) return applyArtBox(el, url, _artRatio.get(url));

  const settle = (img, allowRead) => {
    const { naturalWidth: W, naturalHeight: H } = img;
    if (!W || !H) return;
    // A square sleeve padded to 16:9 at download time carries its bars as
    // PIXELS. No amount of box-fitting removes those — they have to be found.
    const box = allowRead ? contentBox(img, W, H) : { x: 0, y: 0, w: W, h: H, W, H };
    const raw = box.w / box.h;
    box.r = Math.min(Math.max(raw, RATIO_MIN), RATIO_MAX);
    _artRatio.set(url, box);
    applyArtBox(el, url, box);
  };

  // Reading pixels back from a canvas fed by a cross-origin image throws a
  // SecurityError — the canvas is tainted. Every YouTube cover is exactly that,
  // so the padding scan silently returned "nothing to trim" for the entire
  // class of images it was written for, and only ever worked on covers embedded
  // in local files. i.ytimg.com does send Access-Control-Allow-Origin, so
  // asking for the image in CORS mode makes it readable; measured on all four
  // thumbnail variants, tainted without the attribute and readable with it.
  if (ready?.naturalWidth) return settle(ready, true);
  const remote = /^https?:/i.test(url);
  const probe = new Image();
  if (remote) probe.crossOrigin = "anonymous";
  probe.onload = () => settle(probe, true);
  if (remote) {
    // A host that refuses the CORS request fails the load outright. Fall back to
    // a plain fetch: the pixels stay unreadable, but the image's own ratio is
    // still worth having, and it must not be left with the stylesheet's square.
    probe.onerror = () => {
      const plain = new Image();
      plain.onload = () => settle(plain, false);
      plain.src = url;
    };
  }
  probe.src = url;
}

/** Show only `box` of the source image, filling the element. */
function applyArtBox(el, url, box) {
  if (el.dataset.artUrl !== url) return;             // a newer cover won the race
  el.style.aspectRatio = String(box.r);
  if (box.w === box.W && box.h === box.H) {          // nothing trimmed
    el.style.backgroundSize = "cover";
    el.style.backgroundPosition = "center";
    return;
  }
  // Percentage background-size is relative to the element, and percentage
  // background-position places the image so that P% of the overflow sits before
  // it. Both resolve to a uniform scale here because the element was just given
  // the trimmed region's own aspect ratio.
  el.style.backgroundSize = `${(box.W / box.w) * 100}% ${(box.H / box.h) * 100}%`;
  const px = box.W === box.w ? 50 : (box.x / (box.W - box.w)) * 100;
  const py = box.H === box.h ? 50 : (box.y / (box.H - box.h)) * 100;
  el.style.backgroundPosition = `${px}% ${py}%`;
}

/**
 * Find the artwork inside a cover that was padded out to another aspect ratio.
 *
 * Two kinds of padding exist and they need different tests.
 *
 * Flat bars — black, white, a solid colour — are found by walking in from an
 * edge while the column stays uniform. That test is exact, and it is tried
 * first.
 *
 * A BLURRED ENLARGEMENT of the art is the common case and defeats it entirely:
 * a blur is a smooth gradient, so no column is ever uniform and the walk stops
 * on the first pixel. What separates that padding from the artwork is not
 * flatness but DETAIL. A blur has almost no horizontal structure; the edge of
 * the inset artwork is a hard vertical seam. So the second pass measures the
 * horizontal difference between neighbouring columns and looks for that seam,
 * requiring it on both sides and at roughly the same depth — real padding is
 * symmetric, an off-centre photograph is not.
 *
 * Never throws: a cover that cannot be analysed still has to be displayed.
 */
const TRIM_TOL = 14;        // per-channel spread tolerated inside a flat band
const TRIM_MAX = 0.42;      // never eat more than this fraction of a dimension
const SEAM_MIN = 10;        // absolute floor for "this is a real edge, not noise"
const SEAM_RATIO = 3.5;     // ...and it must stand this far above the padding's own texture
const SEAM_ASYM = 0.34;     // flat-band fallback: how far the two sides may differ
const SEAM_QUIET = 0.35;    // padding must be at most this textured vs the picture

function contentBox(img, W, H) {
  const full = { x: 0, y: 0, w: W, h: H, W, H };
  try {
    const S = 160;          // scan a downscale: bars are wide, precision is not the point
    const sw = Math.max(8, Math.min(S, W)), sh = Math.max(8, Math.round(sw * H / W));
    const cv = document.createElement("canvas");
    cv.width = sw; cv.height = sh;
    const ctx = cv.getContext("2d", { willReadFrequently: true });
    if (!ctx) return full;
    ctx.drawImage(img, 0, 0, sw, sh);
    const d = ctx.getImageData(0, 0, sw, sh).data;   // throws if tainted
    const at = (x, y) => { const i = (y * sw + x) * 4; return [d[i], d[i + 1], d[i + 2]]; };
    const near = (a, b) => Math.abs(a[0] - b[0]) <= TRIM_TOL && Math.abs(a[1] - b[1]) <= TRIM_TOL && Math.abs(a[2] - b[2]) <= TRIM_TOL;
    const flatCol = (x, ref) => { for (let y = 0; y < sh; y++) if (!near(at(x, y), ref)) return false; return true; };
    const flatRow = (y, ref) => { for (let x = 0; x < sw; x++) if (!near(at(x, y), ref)) return false; return true; };
    const maxX = Math.floor(sw * TRIM_MAX), maxY = Math.floor(sh * TRIM_MAX);

    // The seam scan runs FIRST and wins. The flat-band walk looks like the
    // exact test but on a blurred backdrop it is not: it compares every column
    // against a single reference pixel taken from the very edge, so padding
    // that drifts vertically stops it after one column on one side while the
    // other side — flatter by luck — is eaten for thirty. Measured on a real
    // cover it claimed 8px of padding on the left and 264px on the right, for
    // a sleeve that actually had 280px on each. It is kept only as a fallback
    // for genuinely solid bars, and only when its two sides agree.
    // Each axis is judged ALONE. Sharing one verdict meant a bogus horizontal
    // band could discard a perfectly good vertical crop and vice versa: several
    // covers whose side bars scored 112 against a threshold of 10 came back
    // untouched, because the row scan had found some spurious pair and the
    // shared sanity check threw the whole result away.
    const axis = (found, n) => (found && found[1] - found[0] >= n * 0.3 && found[0] > 0 && n - 1 - found[1] > 0)
      ? found : [0, n - 1];
    const [l, r] = axis(
      seams(x => colDiff(at, x, sh), sw, maxX)
      || flatBand(x => flatCol(x, at(0, sh >> 1)), x => flatCol(x, at(sw - 1, sh >> 1)), sw, maxX), sw);
    const [t, b] = axis(
      seams(y => rowDiff(at, y, sw), sh, maxY)
      || flatBand(y => flatRow(y, at(sw >> 1, 0)), y => flatRow(y, at(sw >> 1, sh - 1)), sh, maxY), sh);

    const kx = l > 0, ky = t > 0;
    if (!kx && !ky) return full;
    const sx = W / sw, sy = H / sh;
    return {
      x: Math.round((kx ? l : 0) * sx),
      y: Math.round((ky ? t : 0) * sy),
      w: Math.round((kx ? r - l + 1 : sw) * sx),
      h: Math.round((ky ? b - t + 1 : sh) * sy),
      W, H,
    };
  } catch { return full; }   // tainted canvas, no context — show it whole
}

/**
 * Walk in from both edges while the slice stays uniform — the exact test for a
 * solid bar. Returns null unless BOTH sides give way by comparable amounts:
 * one-sided uniformity is a picture with a quiet edge, not a frame.
 */
function flatBand(flatLo, flatHi, n, max) {
  let lo = 0, hi = n - 1;
  while (lo < max && flatLo(lo)) lo++;
  while (hi > n - 1 - max && flatHi(hi)) hi--;
  if (lo === 0 || hi === n - 1) return null;
  const dl = lo, dr = n - 1 - hi;
  if (Math.abs(dl - dr) > Math.max(2, (dl + dr) * SEAM_ASYM)) return null;
  return [lo, hi];
}

/** Mean absolute channel difference between column x and x+1. */
function colDiff(at, x, sh) {
  let s = 0;
  for (let y = 0; y < sh; y++) {
    const a = at(x, y), b = at(x + 1, y);
    s += (Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]) + Math.abs(a[2] - b[2])) / 3;
  }
  return s / sh;
}
/** Same, between rows y and y+1. */
function rowDiff(at, y, sw) {
  let s = 0;
  for (let x = 0; x < sw; x++) {
    const a = at(x, y), b = at(x, y + 1);
    s += (Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]) + Math.abs(a[2] - b[2])) / 3;
  }
  return s / sw;
}

/**
 * Locate the inset's two edges along one axis.
 * @param {(i:number)=>number} diff  difference between slice i and i+1
 * @param {number} n     slices on this axis
 * @param {number} max   deepest slice that may be trimmed
 * @returns {[number, number]|null} inclusive [start, end] of the artwork
 */
function seams(diff, n, max) {
  if (max < 2) return null;
  const g = new Array(n - 1);
  for (let i = 0; i < n - 1; i++) g[i] = diff(i);
  // Baseline = the texture of the padding itself, taken from the OUTERMOST
  // slices only and as a low percentile. A median over the whole trimmable band
  // was contaminated: on a real cover that band reached well past the frame into
  // the artwork, the baseline rose to ~17, the threshold to ~60, and the genuine
  // seam scoring 17 was rejected while a line 19 columns deeper inside the
  // picture passed. The 20th percentile of the outer eighth is padding or
  // nothing.
  const edge = Math.max(2, max >> 2);
  const outer = [...g.slice(0, edge), ...g.slice(n - 1 - edge)].sort((a, b) => a - b);
  const base = outer[Math.floor(outer.length * 0.2)] || 0;
  const need = Math.max(SEAM_MIN, base * SEAM_RATIO);

  const mean = (from, to) => {
    let s = 0, c = 0;
    for (let i = Math.max(0, from); i <= Math.min(n - 2, to); i++) { s += g[i]; c++; }
    return c ? s / c : 0;
  };

  // Search OUTWARD-IN and stop at the first depth that satisfies everything.
  // Ranking candidates by seam strength and preferring shallow ones afterwards
  // was the wrong shape: it let a bold line drawn symmetrically inside the art
  // win outright, and the correction had to guess how much stronger a deeper
  // seam was allowed to be. The outermost credible frame is simply the answer —
  // a frame, by definition, has nothing but padding outside it.
  //
  // Three conditions, all necessary:
  //   • both edges are real seams (min(), so a bold side cannot carry a weak one);
  //   • they sit at the SAME depth — padding added to centre an image is
  //     symmetric, an off-centre picture is not;
  //   • what lies outside is markedly quieter than what lies inside, because
  //     padding is a flat colour or a blur and the artwork is not.
  for (let dp = 1; dp <= max; dp++) {
    const a = g[dp - 1];
    // ±1 on the mirrored side absorbs the rounding of an odd-width source.
    const b = Math.max(g[n - 1 - dp] ?? 0, g[n - 2 - dp] ?? 0, g[n - dp] ?? 0);
    if (a < need || b < need) continue;
    const hi = n - 1 - dp;
    if (hi <= dp) return null;
    const outside = (mean(0, dp - 2) + mean(n - dp, n - 2)) / 2;
    const inside = mean(dp, n - 2 - dp);
    if (outside <= inside * SEAM_QUIET) return [dp, hi];
  }
  return null;
}

function setArtPlaceholder(el, t, artworkToken = "") {
  const retainReadyCover = el.id === "npArt" && el.classList.contains("has-cover")
    && el.dataset.album === albumKey(t);
  if (artworkToken) el.dataset.playbackArtworkToken = artworkToken;
  if (!retainReadyCover) {
    el.classList.remove("has-cover"); el.style.backgroundImage = "";
    el.style.removeProperty("--ov-art-image");
    el.style.background = artColor(t.artist + t.album); el.textContent = artInitial(t);
  }
  el.dataset.album = albumKey(t);
  // Back to the stylesheet's default shape until we know the next cover's, or
  // the previous track's ratio lingers over the placeholder.
  delete el.dataset.artUrl; delete el.dataset.artWanted;
  el.style.aspectRatio = ""; el.style.backgroundSize = ""; el.style.backgroundPosition = "";
}
function artCell(t) {
  // Background on a fixed-size box — the ONE recipe confirmed to render on the
  // user's old WebView (playlist covers). <img> inside these boxes did not.
  if (t.thumbnail && S().showArt) return `<div class="art has-cover" style="background-image:url('${esc(t.thumbnail)}')"></div>`;
  const k = albumKey(t);
  const cov = S().showArt ? coverCache.get(k) : "";
  if (cov) return `<div class="art has-cover" data-album="${esc(k)}" style="background-image:url('${cov}')"></div>`;
  return `<div class="art" data-album="${esc(k)}" style="background:${artColor(t.artist + t.album)}">${esc(artInitial(t))}</div>`;
}
function applyCover(key, url) {
  if (!url) return;
  document.querySelectorAll("#trackList .art, #upNextList .art").forEach(el => { if (el.dataset.album === key) setArtImg(el, url); });
  for (const sel of ["#npArt", "#ovArt"]) { const el = $(sel); if (el && el.dataset.album === key) setArtImg(el, url); }
}
const COVER_CACHE_MAX = 160;
const COVER_CACHE_BYTES = 16 * 1024 * 1024;
let _coverCacheBytes = 0;
function setCoverCache(key, value) {
  const next = value || "";
  if (coverCache.has(key)) {
    _coverCacheBytes -= (coverCache.get(key) || "").length;
    coverCache.delete(key);
  }
  coverCache.set(key, next);
  _coverCacheBytes += next.length;
  while ((coverCache.size > COVER_CACHE_MAX || _coverCacheBytes > COVER_CACHE_BYTES) && coverCache.size > 1) {
    const oldest = coverCache.keys().next().value;
    _coverCacheBytes -= (coverCache.get(oldest) || "").length;
    coverCache.delete(oldest);
  }
}
function fetchCover(t) {
  if (isOnline(t.path)) return; // online art comes from the thumbnail URL
  const k = albumKey(t);
  if (coverCache.has(k)) {
    const u = coverCache.get(k);
    // LRU touch so actively visible / playing albums stay resident.
    if (u) { coverCache.delete(k); coverCache.set(k, u); applyCover(k, u); }
    return;
  }
  setCoverCache(k, ""); // reserve
  invoke("cover", { path: t.path }).then(url => { setCoverCache(k, url || ""); if (url) applyCover(k, url); }).catch(() => {});
}
// Covers load lazily as rows scroll into view (IntersectionObserver) instead of
// firing one file-read per album for the whole 1700-track list at once.
let artObserver = null;
function ensureArtObserver() {
  if (artObserver || typeof IntersectionObserver === "undefined") return;
  artObserver = new IntersectionObserver((entries) => {
    for (const en of entries) {
      if (!en.isIntersecting) continue;
      artObserver.unobserve(en.target);
      const key = en.target.dataset.album;
      if (!key || coverCache.get(key)) { if (key) applyCover(key, coverCache.get(key) || ""); continue; }
      const t = view.find(x => albumKey(x) === key) || library.find(x => albumKey(x) === key);
      if (t) fetchCover(t);
    }
  }, { root: $("#trackList"), rootMargin: "300px" });
}
function hydrateCovers() {
  if (!S().showArt) return;
  ensureArtObserver();
  // Drop the previous targets first. unobserve() above only fires for rows that
  // actually INTERSECT, and the virtual list destroys its rows on every re-slice
  // — so every buffered row and everything scrolled past stayed observed, as a
  // detached node the observer kept alive AND re-tested on every scroll frame.
  // Scrolling a long list once left thousands of them, and the list got choppier
  // the longer the session ran. The next line re-observes everything currently
  // mounted, so nothing is lost.
  if (artObserver) artObserver.disconnect();
  const arts = document.querySelectorAll("#trackList .art[data-album]:not(.has-cover)");
  if (artObserver) arts.forEach(el => artObserver.observe(el));
  else { const seen = new Set(); for (const t of view.slice(0, 60)) { const k = albumKey(t); if (!seen.has(k)) { seen.add(k); fetchCover(t); } } }
}
function refreshView() { if (active.type === "source") openSource(active.id); else if (active.type === "playlist") openPlaylist(active.id); else if (active.type === "online") renderOnlineResults(); else if (active.type === "stats") showStats(); else if (active.type === "history") showHistory(); else if (active.type === "ytfeed") showYtFeed(); else showLibrary(); }

// The Android WebView won't load external network background-images, so YouTube
// covers (i.ytimg…) are proxied through the Rust backend into inline data: URLs
// (which DO render, like local covers). Desktop loads them natively → no-op.
// Values are base64 data: URLs (tens of KB each), so this must not grow without
// bound — browsing a few thousand YouTube results used to retain tens of MB of
// strings for the life of the process, which Android does not forgive. A Map
// iterates in insertion order, so the first key is the oldest: evict that.
const _netThumb = new Map();
const THUMB_CACHE_MAX = 200;
const THUMB_CACHE_BYTES = 12 * 1024 * 1024;
let _netThumbBytes = 0;
function _thumbCache(k, v) {
  const next = v || "";
  if (_netThumb.has(k)) {
    _netThumbBytes -= (_netThumb.get(k) || "").length;
    _netThumb.delete(k);
  }
  _netThumb.set(k, next);
  _netThumbBytes += next.length;
  while ((_netThumb.size > THUMB_CACHE_MAX || _netThumbBytes > THUMB_CACHE_BYTES) && _netThumb.size > 1) {
    const oldest = _netThumb.keys().next().value;
    _netThumbBytes -= (_netThumb.get(oldest) || "").length;
    _netThumb.delete(oldest);
  }
}
// Only a handful of net_image fetches in flight at once: each call occupies a
// backend worker, and a 100-card search page firing them all simultaneously
// used to starve the pool — the first covers painted, the rest never resolved.
const _thumbQ = [];
let _thumbBusy = 0;
const THUMB_PARALLEL = 6;
function _thumbPump() {
  while (_thumbBusy < THUMB_PARALLEL && _thumbQ.length) {
    const job = _thumbQ.shift();
    _thumbBusy++;
    _thumbFetch(job.clean).then(job.res, job.rej).finally(() => { _thumbBusy--; _thumbPump(); });
  }
}
async function _thumbFetch(clean) {
  try {
    const d = await invoke("net_image", { url: clean });
    _thumbCache(clean, d);
    return d;
  } catch (e) {
    // hq720.jpg only exists for HD uploads (404 otherwise) — mqdefault.jpg
    // exists for every video, 320×180, plenty for the card grids.
    const m = clean.match(/i\.ytimg\.com\/vi\/([\w-]{11})\//);
    if (!m) throw e;
    const fb = `https://i.ytimg.com/vi/${m[1]}/mqdefault.jpg`;
    if (fb === clean) throw e;
    const d = await invoke("net_image", { url: fb });
    _thumbCache(clean, d);
    return d;
  }
}
async function netThumb(url) {
  // Any i.ytimg video thumb is normalised straight to /vi/<id>/mqdefault.jpg:
  // plain JPEG (WebViews choke on WebP data: URLs), 320×180 (plenty for the
  // card grids), and it exists for EVERY video — hq720 404s on non-HD uploads
  // and each 404 + fallback used to cost an extra round-trip per card.
  const idm = url.match(/i\.ytimg\.com\/vi(?:_webp)?\/([\w-]{11})\//);
  const clean = idm ? `https://i.ytimg.com/vi/${idm[1]}/mqdefault.jpg` : url;
  const c = _netThumb.get(clean);
  if (c) return c;
  return new Promise((res, rej) => { _thumbQ.push({ clean, res, rej }); _thumbPump(); });
}

const _artworkPaletteCache = new Map();
let _currentArtworkSrc = "";
let _currentArtworkSize = { width: 0, height: 0 };

function cacheArtworkPalette(src, result) {
  if (_artworkPaletteCache.has(src)) _artworkPaletteCache.delete(src);
  _artworkPaletteCache.set(src, result);
  while (_artworkPaletteCache.size > 64) _artworkPaletteCache.delete(_artworkPaletteCache.keys().next().value);
  trimArtworkPaletteCache(_artworkPaletteCache, 16 * 1024 * 1024);
}

function artworkDataIsUsable(value) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(artworkDimensionsAreUsable(img.naturalWidth, img.naturalHeight));
    img.onerror = () => reject(new Error("artwork candidate decode failed"));
    img.src = value;
  });
}

const prepareArtworkData = createSharedArtworkPreparation(async (src) => {
  let imageSrc = src;
  if (/^https?:\/\//.test(src) && IS_NATIVE) {
    try {
      imageSrc = await resolveArtworkSource(
        src,
        candidate => invoke("net_image", { url: candidate }),
        (value, candidate) => artworkSourceCandidates(candidate).length > 1
          ? artworkDataIsUsable(value)
          : true,
      );
    }
    catch { throw new Error("remote artwork proxy failed"); }
  }
  let artworkSize = { width: 0, height: 0, padCrop: 1 };
  const pixels = await new Promise((resolve, reject) => {
    const img = new Image();
    if (/^https?:\/\//.test(imageSrc)) img.crossOrigin = "anonymous";
    img.onload = () => {
      try {
        const W = img.naturalWidth;
        const H = img.naturalHeight;
        let padCrop = 1;
        try {
          const box = contentBox(img, W, H);
          if (box && box.w > 0 && box.h > 0) {
            padCrop = Math.max(box.W / box.w, box.H / box.h);
          }
        } catch {}
        artworkSize = { width: W, height: H, padCrop };
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 24;
        const context = canvas.getContext("2d", { willReadFrequently: true });
        if (!context) throw new Error("canvas unavailable");
        context.drawImage(img, 0, 0, 24, 24);
        resolve(context.getImageData(0, 0, 24, 24).data);
      } catch { reject(new Error("artwork sampling failed")); }
    };
    img.onerror = () => reject(new Error("artwork decode failed"));
    img.src = imageSrc;
  });
  const palette = paletteFromPixels(pixels);
  const result = palette ? { palette, imageSrc, width: artworkSize.width, height: artworkSize.height, padCrop: artworkSize.padCrop || 1 } : null;
  cacheArtworkPalette(src, result);
  return result;
});

async function analyzeArtwork(src) {
  if (_artworkPaletteCache.has(src)) {
    const cached = _artworkPaletteCache.get(src);
    _artworkPaletteCache.delete(src);
    _artworkPaletteCache.set(src, cached);
    return cached;
  }
  return prepareArtworkData(src);
}

let _artworkTransitionToken = 0;

function artworkFadeMs() {
  return SETTINGS.normalizeArtworkTransitionMs(S().artworkTransitionMs);
}

function applyArtworkTheme(src, result, isCurrent = () => true) {
  if (!S().artworkTheme || !isCurrent()) return;
  const token = ++_artworkTransitionToken;
  const root = document.documentElement.style;
  ++_themeApplySeq;
  for (const [name, value] of Object.entries(cssVarsForPalette(result.palette))) root.setProperty(name, value);
  root.setProperty("--app-bg-blur", `${artworkBlurPx(S().bgBlur)}px`);
  root.setProperty("--text-shadow-blur", `${Math.max(2, Math.min(18, artworkBlurPx(S().bgBlur) * 0.6))}px`);
  const text = result.palette.text;
  document.body.classList.toggle("bg-light", (text.r + text.g + text.b) / 3 < 80);

  const nextZoom = artworkZoomForViewport(
    result.width || 0,
    result.height || 0,
    window.innerWidth,
    window.innerHeight,
    result.padCrop || 1,
  );
  const background = artworkBackgroundStyle(result.imageSrc);
  const reduceMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const noAnim = !S().animations || document.body.classList.contains("no-anim") || reduceMotion;
  const hasCurrentBg = document.body.classList.contains("artwork-theme") && Boolean(root.getPropertyValue("--app-bg-image"));

  if (noAnim || !hasCurrentBg) {
    _currentArtworkSize = { width: result.width || 0, height: result.height || 0, padCrop: result.padCrop || 1 };
    root.setProperty("--artwork-zoom", nextZoom.toFixed(3));
    root.setProperty("--app-bg-image", background.image);
    root.removeProperty("--app-bg-next-image");
    root.removeProperty("--artwork-next-zoom");
    document.body.classList.remove("artwork-crossfade");
    document.body.classList.add("has-bg", "artwork-theme");
    diagnostics.record("info", "theme", "artwork_applied", "Artwork palette applied");
    return;
  }

  root.setProperty("--app-bg-next-image", background.image);
  root.setProperty("--artwork-next-zoom", nextZoom.toFixed(3));
  document.body.classList.add("has-bg", "artwork-theme");

  requestAnimationFrame(() => {
    if (_artworkTransitionToken !== token || !isCurrent()) return;
    document.body.classList.add("artwork-crossfade");
    setTimeout(() => {
      if (_artworkTransitionToken !== token || !isCurrent()) return;
      _currentArtworkSize = { width: result.width || 0, height: result.height || 0, padCrop: result.padCrop || 1 };
      root.setProperty("--artwork-zoom", nextZoom.toFixed(3));
      root.setProperty("--app-bg-image", background.image);
      root.removeProperty("--app-bg-next-image");
      root.removeProperty("--artwork-next-zoom");
      document.body.classList.remove("artwork-crossfade");
      diagnostics.record("info", "theme", "artwork_applied", "Artwork palette applied");
    }, artworkFadeMs());
  });
}

function beginArtworkRequest() {
  ++_artworkTransitionToken;
  const root = document.documentElement.style;
  root.removeProperty("--app-bg-next-image");
  root.removeProperty("--artwork-next-zoom");
  document.body.classList.remove("artwork-crossfade");
}

function restoreManualTheme() {
  ++_artworkTransitionToken;
  _currentArtworkSize = { width: 0, height: 0, padCrop: 1 };
  const root = document.documentElement.style;
  root.removeProperty("--app-bg-next-image");
  root.removeProperty("--artwork-next-zoom");
  document.body.classList.remove("artwork-theme", "artwork-crossfade");
  return applyTheme(true);
}

const _artworkThemeState = createArtworkThemeState({
  analyze: analyzeArtwork,
  apply: applyArtworkTheme,
  begin: beginArtworkRequest,
  restore: restoreManualTheme,
  retain(error) {
    diagnostics.record("debug", "theme", "artwork_retained", `Artwork candidate skipped; previous artwork retained${error ? `: ${String(error).slice(0, 140)}` : ""}`);
  },
});

function scheduleArtworkTheme(src) {
  if (!S().artworkTheme) return Promise.resolve(null);
  return _artworkThemeState.use(src).catch(error => {
    diagnostics.record("warn", "theme", "artwork_failed", `Artwork background failed; committed artwork retained: ${String(error).slice(0, 140)}`);
    return null;
  });
}

function setCurrentArtwork(src, artworkToken = "") {
  if (artworkToken && !_playbackArtworkGate.isCurrent(artworkToken)) return;
  const next = String(src || "");
  if (artworkToken && !_playbackArtworkGate.acceptSource(artworkToken, next)) return;
  if (!artworkToken && !next) _playbackArtworkGate.clearSource();
  _currentArtworkSrc = next;
  if (S().artworkTheme) scheduleArtworkTheme(_currentArtworkSrc);
}

function updateArtworkZoom() {
  if (!S().artworkTheme || !_currentArtworkSrc) return;
  const zoom = artworkZoomForViewport(
    _currentArtworkSize.width,
    _currentArtworkSize.height,
    window.innerWidth,
    window.innerHeight,
    _currentArtworkSize.padCrop || 1,
  );
  document.documentElement.style.setProperty("--artwork-zoom", zoom.toFixed(3));
}

window.addEventListener("resize", updateArtworkZoom, { passive: true });

function proxyCovers(root) {
  const scope = root || document;
  // Song/video thumbnails are real <img> elements — universal, no WebView
  // background-painting or box-sizing quirks (the old device rendered fixed-size
  // background boxes like playlists but NOT the padding-ratio ones). Set the src
  // from the proxy on Android, straight from the network on desktop.
  scope.querySelectorAll("img[data-net]").forEach(el => {
    const src = el.dataset.net;
    if (!src || el.dataset.done === src) return;
    el.dataset.done = src;
    // Last resort when the proxy fails (offline burst, unknown host): point the
    // <img> at the network URL directly — some WebViews do load plain <img>
    // sources even though they refuse background-images.
    if (IS_ANDROID && /^https?:\/\//.test(src)) netThumb(src).then(d => { el.src = d; }).catch(() => { el.src = src; });
    else el.src = src;
  });
  // background-image covers (songs, videos, playlists, artist avatar,
  // now-playing, download rows) — all fixed-height boxes. EVERY remote cover
  // is proxied to a data: URL on EVERY platform: network background-images
  // are unreliable across the engines this app actually runs on (old Android
  // WebView blocks them all; the user's desktop WebKitGTK — NVIDIA/Wayland,
  // broken EGL in the container — stopped painting them too, whatever the URL
  // form). data: URLs are the one path that provably renders everywhere
  // (local covers, now-playing art). net_image caches per URL, so a page of
  // results costs one fetch per unique thumb.
  scope.querySelectorAll(".art.has-cover, .yc-thumb, .pc-thumb, .ac-avatar, .pd-cover, .pd-thumb, .np-art.has-cover, .ov-art.has-cover, .dl-cover.has-cover, .reco-thumb").forEach(el => {
    const m = String(el.style.backgroundImage || "").match(/url\(['"]?(https:\/\/[^'")]+)['"]?\)/);
    if (!m || el.dataset.proxied === m[1]) return;
    const src = m[1];
    el.dataset.proxied = src;
    netThumb(src).then(d => { el.style.backgroundImage = `url("${d}")`; }).catch(() => { delete el.dataset.proxied; });
  });
}

// ─── Online tracks (YouTube via yt-dlp, same approach as play_yt_audio.sh) ───
// Online tracks live under pseudo-paths "yt:<videoId>" so queue/playlist/selection
// logic works unchanged. Metadata for playlist members persists in store "online".
const onlineIndex = new Map(); // "yt:<id>" -> track
const durationPending = new Map();
function isOnline(p) { return String(p || "").startsWith("yt:"); }
function ytId(p) { return String(p).slice(3); }
function onlineFromResult(r) {
  const path = "yt:" + r.id;
  return { path, title: r.title, artist: r.artist, album: "YouTube", duration_secs: r.duration_secs, gain: 1, thumbnail: r.thumbnail || youtubeThumbnailFor(path), views: r.views || 0 };
}

const lyricsCache = new Map();
let lyricsState = { path: "", result: null, timed: [], active: -1, open: false, loading: false };
let lyricsLookupSeq = 0;
let lyricsPrimeQueue = Promise.resolve();
const alternativeRecovering = new Set();

function lyricsLanguage() {
  return S().lyricsLanguageMode === "custom" ? (S().lyricsLanguage || "en") : "original";
}
function resetLyrics(path = "") {
  lyricsLookupSeq++;
  lyricsState = { path, result: null, timed: [], active: -1, open: lyricsState.open, loading: false };
  renderLyrics();
}
function renderLyrics() {
  const panel = $("#npLyrics");
  if (!panel) return;
  panel.hidden = !lyricsState.open;
  const btn = $("#npLyricsBtn");
  if (btn) {
    btn.classList.toggle("active", lyricsState.open);
    btn.setAttribute("aria-pressed", String(lyricsState.open));
  }
  const status = $("#npLyricsStatus"), host = $("#npLyricsLines");
  if (!lyricsState.open) return;
  status.hidden = false;
  host.innerHTML = "";
  if (lyricsState.loading) { status.textContent = "Searching captions and lyrics…"; return; }
  const result = lyricsState.result;
  if (!result) { status.textContent = "No lyrics loaded. Select Lyrics to search."; return; }
  status.textContent = `${result.source} · ${result.language || "original"}${result.saved_path ? " · saved locally" : ""}`;
  if (lyricsState.timed.length) {
    host.innerHTML = lyricsState.timed.map((line, index) => `<div class="lyric-line${index === lyricsState.active ? " active" : ""}" data-lyric="${index}">${esc(line.text)}</div>`).join("");
  } else {
    host.innerHTML = `<div class="np-lyrics-plain">${plainLyricsLines(result.content).map(esc).join("<br>")}</div>`;
  }
}
function renderLyricsAt(seconds) {
  if (!lyricsState.open || !lyricsState.timed.length) return;
  const next = activeLyricIndex(lyricsState.timed, seconds);
  if (next === lyricsState.active) return;
  $("#npLyricsLines [data-lyric].active")?.classList.remove("active");
  lyricsState.active = next;
  const line = next >= 0 ? $(`#npLyricsLines [data-lyric="${next}"]`) : null;
  if (line) { line.classList.add("active"); line.scrollIntoView({ block: "center", behavior: S().smoothScroll ? "smooth" : "auto" }); }
}
async function lookupLyrics(t, path, { manual = false, show = false } = {}) {
  if (!IS_NATIVE || !t || !path) return false;
  if (show) lyricsState.open = true;
  const bindUi = show || lyricsState.path === path;
  const language = lyricsLanguage();
  const key = `${path}|${language}|${S().lyricsSaveLocal ? 1 : 0}`;
  const cached = lyricsCache.get(key);
  if (cached) {
    if (bindUi) { lyricsState = { path, result: cached, timed: parseTimedLyrics(cached.content, cached.format), active: -1, open: lyricsState.open, loading: false }; renderLyrics(); }
    return true;
  }
  const seq = bindUi ? ++lyricsLookupSeq : lyricsLookupSeq;
  if (bindUi) { lyricsState = { path, result: null, timed: [], active: -1, open: lyricsState.open, loading: true }; renderLyrics(); }
  try {
    const result = await invoke("lyrics_lookup", {
      title: t.title || "", artist: t.artist || "Unknown Artist", album: t.album || "",
      duration: Math.max(0, Math.round(Number(t.duration_secs) || 0)), language,
      youtubeId: videoIdOf(path) || null, youtubeCaptions: S().lyricsYoutubeCaptions !== false,
      lrclib: S().lyricsLrclib !== false, saveLocal: !!S().lyricsSaveLocal,
      mediaPath: !isOnline(path) && !String(path).startsWith("remote:") ? path : null,
    });
    lyricsCache.set(key, result);
    if (!bindUi) return true;
    if (seq !== lyricsLookupSeq || lyricsState.path !== path) return true;
    lyricsState = { path, result, timed: parseTimedLyrics(result.content, result.format), active: -1, open: lyricsState.open, loading: false };
    renderLyrics(); return true;
  } catch (error) {
    if (seq === lyricsLookupSeq && lyricsState.path === path) { lyricsState.loading = false; renderLyrics(); }
    if (manual) flash(String(error).slice(0, 150));
    return false;
  }
}
function primeLyrics(t, path) {
  resetLyrics(path);
  if (S().autoLyrics) void lookupLyrics(t, path);
}
function queueLyricsLookup(t, path) {
  lyricsPrimeQueue = lyricsPrimeQueue.catch(() => {}).then(async () => {
    await lookupLyrics(t, path);
    await sleep(300); // LRCLIB asks sequential clients to pace requests.
  });
}

async function findAlternativeSource(path, { manual = false, play = false, download = false } = {}) {
  if (!IS_NATIVE || !path || alternativeRecovering.has(path)) return false;
  const original = trackByPath(path) || onlineIndex.get(path);
  if (!original) { if (manual) flash("Track metadata is unavailable"); return false; }
  alternativeRecovering.add(path);
  try {
    let duration = Math.round(Number(original.duration_secs) || 0);
    const sourceId = videoIdOf(path);
    if (!duration && sourceId) duration = Math.round(Number(await invoke("yt_duration", { id: sourceId }).catch(() => 0)) || 0);
    if (!duration) { if (manual) flash("A known duration is required for strict matching"); return false; }
    const query = `${original.artist || ""} ${original.title || ""} official audio`.trim();
    const candidates = (await invoke("yt_search", { query, limit: 20, offset: 0 })).map(onlineFromResult);
    const match = pickAlternativeSource({ ...original, duration_secs: duration }, candidates);
    if (!match) { if (manual) flash("No strict public match found"); return false; }
    const candidate = { ...match.candidate, title: original.title, artist: original.artist, album: original.album || match.candidate.album, gain: original.gain || 1 };
    if (manual && !await askConfirm("Use this public alternative?", `${match.candidate.title} — ${match.candidate.artist} · ${fmtDur(match.candidate.duration_secs)} · match ${match.score}%`, "Use source", "Cancel")) return false;
    onlineIndex.set(candidate.path, candidate);
    PL.replacePath(path, candidate.path);
    library = library.map(track => track.path === path ? candidate : track);
    queue = queue.map(item => item === path ? candidate.path : item);
    if (selected.delete(path)) selected.add(candidate.path);
    await Promise.all([saveOnline(), saveLibrary(), savePlayback()]);
    renderPlaylists(); refreshView();
    if (download) downloadTracks([candidate.path], true);
    if (play) {
      const index = queue.indexOf(candidate.path);
      if (index >= 0) await hardPlay(index);
    }
    if (manual) flash("Public alternative selected");
    return true;
  } catch (error) {
    if (manual) flash(`Alternative search failed: ${String(error).slice(0, 110)}`);
    return false;
  } finally { alternativeRecovering.delete(path); }
}
function ensureOnlineTrack(p) {
  let t = trackByPath(p) || onlineIndex.get(p);
  if (!t && isOnline(p)) {
    const id = ytId(p);
    t = { path: p, title: id ? `YouTube Track (${id})` : p, artist: "YouTube", album: "YouTube", duration_secs: 0, gain: 1, thumbnail: youtubeThumbnailFor(p) };
    onlineIndex.set(p, t);
  }
  return t;
}
function fmtViews(n) {
  n = Number(n) || 0;
  if (!n) return "";
  if (n >= 1e9) return `${(n / 1e9).toFixed(1).replace(/\.0$/, "")}B views`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1).replace(/\.0$/, "")}M views`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1).replace(/\.0$/, "")}K views`;
  return `${n} views`;
}
async function saveOnline({ strict = false } = {}) {
  // Persist the whole index (capped): it also restores title/artist/artwork of
  // downloaded mp3 files that have no embedded tags (see enrichLibrary).
  const entries = [...onlineIndex.entries()].slice(-4000);
  try {
    await storeSave("online", JSON.stringify(Object.fromEntries(entries)));
  } catch (error) {
    if (strict) throw error;
    console.error("[online] save:", error);
  }
}

function hydrateMissingDuration(path, expectedTrack, expectedSeq) {
  if (!IS_NATIVE || Number(expectedTrack?.duration_secs) > 0) return;
  const onlinePath = isOnline(path);
  const id = videoIdOf(path);
  if (onlinePath && !id) return;
  const key = onlinePath ? `yt:${id}` : `local:${path}`;
  let pending = durationPending.get(key);
  if (!pending) {
    pending = (onlinePath
      ? invoke("yt_duration", { id })
      : invoke("local_duration", { path }).catch(() => id ? invoke("yt_duration", { id }) : 0))
      .then(value => Math.max(0, Math.floor(Number(value) || 0)))
      .catch(() => 0)
      .finally(() => durationPending.delete(key));
    durationPending.set(key, pending);
  }
  pending.then(duration => {
    if (!duration) return;
    let libraryChanged = false;
    for (const track of library) {
      if (track.path === path || (id && videoIdOf(track.path) === id)) {
        if (!(Number(track.duration_secs) > 0)) { track.duration_secs = duration; libraryChanged = true; }
      }
    }
    const online = id ? onlineIndex.get(`yt:${id}`) : null;
    if (online && !(Number(online.duration_secs) > 0)) online.duration_secs = duration;
    if (libraryChanged) void saveLibrary();
    if (online) void saveOnline();
    if (expectedSeq !== playSeq || curIndex < 0 || queue[curIndex] !== path) return;
    const current = trackByPath(path) || expectedTrack;
    const currentDuration = Number(current?.duration_secs) || duration;
    $("#totTime").textContent = fmtDur(currentDuration);
    const seek = $("#seek");
    seek.max = currentDuration;
    _seekCap = { path, cap: currentDuration };
    renderSeek(wallPos());
    renderNpPanel();
    mediaUpdate(current);
  });
}
async function loadOnline() {
  const raw = await storeLoad("online");
  if (raw) {
    try {
      const d = JSON.parse(raw);
      let repaired = false;
      for (const k of Object.keys(d)) {
        const track = d[k];
        if (track && !track.thumbnail) {
          const thumbnail = youtubeThumbnailFor(k);
          if (thumbnail) { track.thumbnail = thumbnail; repaired = true; }
        }
        onlineIndex.set(k, track);
      }
      if (repaired) await saveOnline();
    } catch {}
  }
}

// ─── Resume where you left off (Settings → Playback) ───
// Persist the current queue + track + position so the next launch restores it,
// PAUSED, at the same spot. Saved on pause / track change / periodically.
let _lastSavePos = -1, _lastQueueSig = "";
function savePlayback() {
  if (!S().resumePlayback) return;
  if (curIndex < 0 || !queue.length) {
    void storeSaveQuietly("playback", "");
    void storeSaveQuietly("playbackq", "");
    _lastQueueSig = "";
    return;
  }
  if (playing && !queueSettled) return; // hardPlay in flight: wallPos still carries the previous track
  const pos = Math.round(wallPos());
  if (pos === _lastSavePos && !playing) return; // avoid redundant writes
  _lastSavePos = pos;
  // The QUEUE is written separately, and only when it actually changes. It used
  // to ride along in every periodic save: a full-library queue is ~200 KB of
  // JSON rewritten every ~4 s of playback (~3 MB/min) when the only fields that
  // moved were `index` and `position`. On phone flash that is a recurring hitch
  // and pointless wear.
  const sig = queueSignature(queue);
  if (sig !== _lastQueueSig) {
    _lastQueueSig = sig;
    void storeSaveQuietly("playbackq", sig);
  }
  void storeSaveQuietly("playback", JSON.stringify({ index: curIndex, position: pos, shuffle }));
}
async function persistCleanupPlayback(generation) {
  if (!S().resumePlayback) return true;
  const saved = await persistLatestGeneration(
    cleanupPlaybackGeneration,
    generation,
    () => {
      const savedQueue = [...queue];
      const savedIndex = curIndex;
      const hasPlayback = savedIndex >= 0 && savedQueue.length;
      return {
        queue: hasPlayback ? savedQueue : [],
        index: hasPlayback ? savedIndex : -1,
        position: hasPlayback ? Math.round(wallPos()) : -1,
        shuffle,
      };
    },
    snapshot => storeSave(
      "playback",
      snapshot.position < 0 ? "" : JSON.stringify(snapshot),
    ),
  );
  // The atomic cleanup snapshot embeds its queue. Leave the split-queue cache
  // dirty so the next ordinary periodic save refreshes playbackq before it
  // writes the lightweight playback marker again.
  _lastQueueSig = "";
  _lastSavePos = saved.position;
  return true;
}
async function restorePlayback() {
  if (!S().resumePlayback) return;
  const raw = await storeLoad("playback");
  if (!raw) return;
  let st; try { st = JSON.parse(raw); } catch { return; }
  if (!st || st.index == null) return;
  // Back-compat: older builds stored the queue inside "playback" itself, so an
  // existing install must still resume from that shape.
  let q = Array.isArray(st.queue) ? st.queue : null;
  if (!q) {
    const rawQ = await storeLoad("playbackq");
    if (rawQ) { try { const p = JSON.parse(rawQ); if (Array.isArray(p)) q = p; } catch {} }
  }
  if (!q || !q.length) return;
  st.queue = q;
  queue = st.queue;
  curIndex = Math.min(Math.max(0, st.index), queue.length - 1);
  shuffle = !!st.shuffle; updateShuffleBtn();
  const t = trackByPath(effectivePath(queue[curIndex])) || trackByPath(queue[curIndex]);
  if (!t) { queue = []; curIndex = -1; return; }
  _resumePos = Math.max(0, st.position || 0);
  _needsStart = true;
  updateNowPlaying(t, queue[curIndex]);   // show metadata (this resets the seek bar)
  playing = false; stopPolling(); setPlayIcon(false);
  wallStart(_resumePos); wallPause();      // freeze the wall clock at the saved spot
  renderSeek(_resumePos);
  updatePlayingRow();
}

// ─── Listening history (Settings → Playback: keep 0…1000 titles) ───
let history2 = [];
async function loadHistory() {
  const raw = await storeLoad("history");
  if (raw) { try { history2 = JSON.parse(raw); } catch {} }
  if (!Array.isArray(history2)) history2 = [];
}
function saveHistory() { void storeSaveQuietly("history", JSON.stringify(history2.slice(0, 1000))); }
function recordHistory(t, path) {
  const lim = Math.max(0, Math.min(1000, Number(S().historyLimit) || 0));
  if (!lim) { if (history2.length) { history2 = []; saveHistory(); } return; }
  if (!t) return;
  const p = path || t.path;
  history2 = history2.filter(h => h.path !== p); // most-recent, no dupes
  history2.unshift({ path: p, title: t.title || "", artist: t.artist || "", album: t.album || "", thumbnail: t.thumbnail || "", duration_secs: t.duration_secs || 0, at: Date.now() });
  if (history2.length > lim) history2.length = lim;
  saveHistory();
}
// ─── Play counter ───
// The history cannot serve as a base: it deduplicates by track, so it only
// ever knows *when*, never *how many times*. Hence a separate counter:
// { path: { n, secs, first, last, title, artist, album } }.
//
// A play only counts after PLAY_THRESHOLD_S seconds actually heard. Without
// that threshold, flicking through a library with Next would inflate counters
// for tracks nobody listened to, and the ranking would end up measuring
// skipping rather than taste.
const PLAY_THRESHOLD_S = 30;
let plays = {};
// The current track, committed only on its way out. Backed by wallPos(), which
// gives the time ACTUALLY played — pauses are already excluded from it, which
// a plain timer could only reproduce by re-arming itself on every resume.
let _curPlay = null;
let _skipCommit = false; // don't score the outgoing track (engine pause/resume retry)

async function loadPlays() {
  const raw = await storeLoad("plays");
  if (raw) { try { plays = JSON.parse(raw) || {}; } catch { plays = {}; } }
  if (typeof plays !== "object" || !plays) plays = {};
}
function savePlays() { void storeSaveQuietly("plays", JSON.stringify(plays)); }

// Commits the track that just ended, if it was heard long enough.
// Call it BEFORE the next wallStart(): after that the clock has restarted from
// zero and the played time is gone.
function commitPlay() {
  if (_skipCommit) { _skipCommit = false; return; }
  const p = _curPlay;
  _curPlay = null;
  if (!p) return;
  const played = wallPos();
  if (played < p.need) return;
  const e = plays[p.path] || { n: 0, secs: 0, first: Date.now() };
  e.n++;
  e.secs += Math.round(played);
  e.last = Date.now();
  // Metadata is copied in: a track removed from the library must stay readable
  // in the stats, otherwise the ranking grows holes over time.
  e.title = p.t.title || e.title || "";
  e.artist = p.t.artist || e.artist || "";
  e.album = p.t.album || e.album || "";
  plays[p.path] = e;
  savePlays();
}

// Opens tracking for a track. The threshold adapts to short titles: otherwise a
// 40s interlude could never reach 30s of useful playback after the slightest
// skip, and would never exist in the stats at all.
function armPlayCount(t, path) {
  // No commitPlay() here: by this point wallStart(0) has already reset the clock
  // and the previous track's time is gone. The commit happens explicitly BEFORE,
  // on every track-change path.
  if (!t || !path) return;
  const dur = Number(t.duration_secs) || 0;
  const need = dur && dur < PLAY_THRESHOLD_S * 2 ? Math.max(5, dur / 2) : PLAY_THRESHOLD_S;
  _curPlay = { path, t, need };
}

// ─── Listening stats ───
// Everything derives from `plays`. Entries with no committed play are absent,
// so "least played" reads among what has ALREADY been played at least once,
// and never-played library tracks are counted separately — mixing the two would
// give a ranking dominated by tracks nobody ever opened.
function statsAgg() {
  const rows = Object.entries(plays).map(([path, e]) => ({ path, ...e }));
  const total = rows.reduce((a, r) => a + (r.n || 0), 0);
  const secs = rows.reduce((a, r) => a + (r.secs || 0), 0);

  const by = (key) => {
    const m = new Map();
    for (const r of rows) {
      const k = (r[key] || "").trim() || "—";
      const cur = m.get(k) || { name: k, n: 0, secs: 0, tracks: new Set() };
      cur.n += r.n || 0; cur.secs += r.secs || 0; cur.tracks.add(r.path);
      m.set(k, cur);
    }
    return [...m.values()].map(x => ({ ...x, tracks: x.tracks.size }));
  };

  const neverPlayed = library.filter(t => !plays[t.path]).length;
  const first = rows.reduce((value, row) => Math.min(value, Number(row.first) || value), Date.now());
  const days = rows.length ? Math.max(1, Math.ceil((Date.now() - first) / 86400000)) : 0;
  const coverage = library.length ? Math.round(((library.length - neverPlayed) / library.length) * 100) : 0;
  return { rows, total, secs, artists: by("artist"), albums: by("album"), neverPlayed, days, coverage };
}

function fmtLong(s) {
  s = Math.max(0, Math.round(s || 0));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
  if (h) return `${h} h ${String(m).padStart(2, "0")}`;
  if (m) return `${m} min`;
  return `${s} s`;
}

function statRows(list, labelKey, max, opts = {}) {
  if (!list.length) return `<div class="st-empty">No plays yet</div>`;
  const top = list[0]?.n || 1;
  return list.slice(0, max).map((r, i) => `
    <div class="st-row" ${opts.path ? `data-path="${esc(r.path)}"` : ""}>
      <span class="st-rank">${i + 1}</span>
      <span class="st-name" title="${esc(r[labelKey] || "")}">${esc(r[labelKey] || "—")}${opts.sub && r[opts.sub] ? `<span class="st-sub">${esc(r[opts.sub])}</span>` : ""}</span>
      <span class="st-bar"><i style="width:${Math.max(3, Math.round((r.n / top) * 100))}%"></i></span>
      <span class="st-n">${r.n}<span class="st-unit">×</span></span>
      <span class="st-time">${fmtLong(r.secs)}</span>
    </div>`).join("");
}

function showStats() {
  active = { type: "stats", id: "" };
  markActive();
  selected.clear();
  const s = statsAgg();
  const byPlays = [...s.rows].sort((a, b) => b.n - a.n || b.secs - a.secs);
  const leastPlayed = [...s.rows].sort((a, b) => a.n - b.n || a.secs - b.secs);
  const byArtist = [...s.artists].sort((a, b) => b.n - a.n);
  const leastArtist = [...s.artists].sort((a, b) => a.n - b.n);
  const byAlbum = [...s.albums].sort((a, b) => b.n - a.n);

  setViewHead({
    icon: IC.disc,
    title: "Listening stats",
    subtitle: s.total
      ? `${s.total} play${s.total === 1 ? "" : "s"} · ${fmtLong(s.secs)} listened · ${s.rows.length} distinct track${s.rows.length === 1 ? "" : "s"}${s.neverPlayed ? ` · ${s.neverPlayed} never played` : ""}`
      : "No plays counted yet",
    actions: s.total ? `<button id="stReset" class="btn-line sm">${ic(IC.undo)} Reset stats</button>` : "",
  });
  showListChrome(false);
  // Belt + suspenders: this writes straight into the virtualized #trackList.
  // If _virt is still set from the previous list view, the persistent scroll
  // listener runs _virtSlice() on the flat stats markup and wipes it — which is
  // exactly the "stats panel vanishes as soon as you scroll" bug. renderTracks()
  // (history / library / playlist) resets _virt; be explicit here too.
  _virt = null;
  const host = $("#trackList");
  host.classList.remove("yt-grid");

  if (!s.total) {
    // An explicit message rather than an empty grid: counting was just
    // introduced, nobody can guess they have to listen first.
    host.innerHTML = `<div class="empty"><div class="empty-ico">${IC.disc}</div>
      No plays counted yet.<br>
      A play counts after ${PLAY_THRESHOLD_S}s actually heard — pauses do not count,
      and flicking through the library with Next inflates nothing.<br>
      Counting starts now: the past history never held this information.</div>`;
    return;
  }

  const topPlayCount = byPlays[0]?.n || 0;
  const playedInLibrary = Math.max(0, library.length - s.neverPlayed);
  const coverageLabel = playedInLibrary > 0 && !s.coverage ? "&lt;1" : String(s.coverage);
  host.innerHTML = `
    <div class="st-wrap">
      <div class="st-hero">
        <div class="st-metric st-metric-primary"><span>Listening time</span><strong>${fmtLong(s.secs)}</strong><small>${s.days} active-day span</small></div>
        <div class="st-metric"><span>Total plays</span><strong>${s.total.toLocaleString()}</strong><small>${(s.secs / Math.max(1, s.total) / 60).toFixed(1)} min average</small></div>
        <div class="st-metric"><span>Tracks discovered</span><strong>${s.rows.length.toLocaleString()}</strong><small>${s.neverPlayed.toLocaleString()} still unplayed</small></div>
        <div class="st-metric st-coverage"><span>Library coverage</span><strong>${coverageLabel}%</strong><small>${library.length.toLocaleString()} track${library.length === 1 ? "" : "s"} in library</small></div>
      </div>
      <div class="st-spotlight">
        <span class="st-spotlight-kicker">Your current favorite</span>
        <strong>${esc(byPlays[0]?.title || "—")}</strong>
        <span>${esc(byPlays[0]?.artist || "Unknown artist")} · ${topPlayCount} play${topPlayCount === 1 ? "" : "s"} · ${fmtLong(byPlays[0]?.secs || 0)}</span>
      </div>
      <div class="st-grid">
        <div class="st-card"><div class="st-h">Most played tracks</div>${statRows(byPlays, "title", 15, { path: true, sub: "artist" })}</div>
        <div class="st-card"><div class="st-h">Least played tracks</div>${statRows(leastPlayed, "title", 15, { path: true, sub: "artist" })}</div>
        <div class="st-card"><div class="st-h">Top artists</div>${statRows(byArtist, "name", 15)}</div>
        <div class="st-card"><div class="st-h">Least played artists</div>${statRows(leastArtist, "name", 10)}</div>
        <div class="st-card st-wide"><div class="st-h">Top albums</div>${statRows(byAlbum, "name", 12)}</div>
      </div>
      <div class="st-note">A play counts after ${PLAY_THRESHOLD_S}s actually heard — half the duration for short tracks. Pauses are excluded.</div>
    </div>`;

  // Un clic sur un morceau le lance, comme partout ailleurs dans l'app.
  host.querySelectorAll(".st-row[data-path]").forEach(el => el.addEventListener("click", () => {
    const p = el.dataset.path;
    const t = trackByPath(p);
    if (!t) { flash("That track is no longer in your library"); return; }
    view = [t]; queue = [p]; curIndex = -1;
    hardPlay(0);
  }));

  $("#stReset")?.addEventListener("click", async () => {
    if (!await askConfirm("Reset listening stats?", "Counters go back to zero. Your tracks and playlists are untouched.", "Reset")) return;
    plays = {}; savePlays(); showStats();
    flash("Listening stats reset");
  });
}

function showHistory() {
  active = { type: "history", id: "" };
  markActive();
  selected.clear();
  const tracks = history2.map(h => trackByPath(h.path) || h).filter(Boolean);
  setViewHead({ icon: IC.clock, title: "Recently played", subtitle: `${tracks.length} track${tracks.length === 1 ? "" : "s"}`, actions: tracks.length ? `<button id="histClear" class="btn-line sm">${ic(IC.trash)} Clear history</button>` : "" });
  renderTracks(tracks, true); // keep recency order (presorted)
  const cb = $("#histClear"); if (cb) cb.addEventListener("click", () => { history2 = []; saveHistory(); showHistory(); });
}
// Downloaded files are named "Title [videoId].mp3"; when the mp3 has no tags
// (older downloads), borrow title/artist/artwork from the online metadata.
function enrichLibrary() {
  let changed = 0;
  for (const t of library) {
    if (t.thumbnail) continue;
    const m = String(t.path).match(/\[([A-Za-z0-9_-]{11})\]\.[a-z0-9]+$/);
    if (!m) continue;
    const o = onlineIndex.get("yt:" + m[1]);
    let repaired = false;
    if (o) {
      if (o.title && t.title.includes(`[${m[1]}]`)) { t.title = o.title; repaired = true; }
      if (o.artist && (!t.artist || t.artist === "Unknown Artist")) { t.artist = o.artist; repaired = true; }
      if (!t.album || t.album === "Unknown Album") { t.album = "YouTube"; repaired = true; }
    }
    const thumbnail = o?.thumbnail || youtubeThumbnailFor(t.path);
    if (thumbnail) { t.thumbnail = thumbnail; repaired = true; }
    if (repaired) changed++;
  }
  return changed;
}

// Playlists store absolute file paths. When the user moves their music to a new
// folder (or a drive that held it is unplugged and the files now live elsewhere,
// e.g. ~/Desktop/music), those stored paths go dead and the tracks silently
// vanish from the playlist view (openPlaylist drops any path not in the library).
// Re-point every dead local path to where its file lives now (see createRelinker).
function relinkPlaylists() {
  const known = new Set(library.map(t => t.path));
  const dead = new Set();
  for (const pl of PL.getPlaylists())
    for (const p of pl.paths)
      if (!isOnline(p) && !known.has(p)) dead.add(p);
  const relink = createRelinker(known, dead);
  let fixed = 0;
  for (const p of dead) {
    const target = relink(p);
    if (target && target !== p) { PL.replacePath(p, target); fixed++; }
  }
  return fixed;
}

// ─── In-app dialogs (replaces the ugly native prompt()/confirm() popups) ───
let _dlgResolve = null, _dlgHasInput = false, _dlgPlaylist = false;
function dlgClose(val) {
  $("#dlgModal").hidden = true;
  const r = _dlgResolve; _dlgResolve = null;
  r?.(val);
}
function askText(title, { placeholder = "", value = "", ok = "OK" } = {}) {
  return new Promise(res => {
    _dlgResolve = res; _dlgHasInput = true; _dlgPlaylist = false;
    $("#dlgTitle").textContent = title;
    $("#dlgMsg").hidden = true;
    const inp = $("#dlgInput");
    inp.hidden = false; inp.placeholder = placeholder; inp.value = value;
    $("#dlgSaveRow").hidden = true;
    $("#dlgOk").textContent = ok;
    $("#dlgCancel").textContent = "Cancel";
    $("#dlgModal").hidden = false;
    setTimeout(() => inp.focus(), 0);
  });
}
function askConfirm(title, msg = "", ok = "OK", cancel = "Cancel") {
  return new Promise(res => {
    _dlgResolve = res; _dlgHasInput = false; _dlgPlaylist = false;
    $("#dlgTitle").textContent = title;
    $("#dlgMsg").textContent = msg; $("#dlgMsg").hidden = !msg;
    $("#dlgInput").hidden = true;
    $("#dlgSaveRow").hidden = true;
    $("#dlgOk").textContent = ok;
    $("#dlgCancel").textContent = cancel;
    $("#dlgModal").hidden = false;
    setTimeout(() => $("#dlgOk").focus(), 0);
  });
}
function askPlaylistName(title = "New playlist") {
  return new Promise(res => {
    _dlgResolve = res; _dlgHasInput = true; _dlgPlaylist = true;
    $("#dlgTitle").textContent = title;
    $("#dlgMsg").hidden = true;
    const inp = $("#dlgInput");
    inp.hidden = false; inp.placeholder = "Playlist name"; inp.value = "";
    $("#dlgSaveLocal").checked = false; $("#dlgSaveRow").hidden = false;
    $("#dlgOk").textContent = "Create"; $("#dlgCancel").textContent = "Cancel";
    $("#dlgModal").hidden = false;
    setTimeout(() => inp.focus(), 0);
  });
}
function wireDialogs() {
  const value = () => _dlgPlaylist
    ? { name: $("#dlgInput").value.trim(), saveLocally: $("#dlgSaveLocal").checked }
    : (_dlgHasInput ? $("#dlgInput").value.trim() : true);
  $("#dlgOk").addEventListener("click", () => dlgClose(value()));
  $("#dlgCancel").addEventListener("click", () => dlgClose(_dlgHasInput ? null : false));
  $("#dlgInput").addEventListener("keydown", e => { if (e.key === "Enter") dlgClose(value()); });
  $("#dlgModal").addEventListener("click", e => { if (e.target.id === "dlgModal") dlgClose(null); });
}

function flash(msg) {
  let el = $("#toast");
  if (!el) {
    el = document.createElement("div");
    el.id = "toast";
    el.className = "toast";
    el.setAttribute("role", "status");
    el.setAttribute("aria-live", "polite");
    document.body.appendChild(el);
  }
  // Hard cap so a stray long string (e.g. a stream URL) can never blow up the UI.
  const s = String(msg);
  el.textContent = s.length > 200 ? s.slice(0, 200) + "…" : s;
  el.classList.add("show");
  clearTimeout(el._t); el._t = setTimeout(() => el.classList.remove("show"), 1800);
}

// ─── View header ───
function setViewHead({ icon = "", title = "", subtitle = "", actions = "" }) {
  // The "For you" rail is a SIBLING of #trackList, so a view that only rewrites
  // the track list leaves it behind — recommendations then sat on top of a
  // playlist or a search result. Only showLibrary re-adds it (right after this
  // runs), so clearing it at every view switch is the one reliable place.
  $("#recoRail")?.remove();
  const head = $("#viewHead");
  head.classList.remove("has-playlist-banner");
  head.style.removeProperty("--playlist-banner-image");
  head.style.removeProperty("--playlist-image-opacity");
  // One row for the whole list header: the sort control sits with the actions
  // instead of taking a row of its own above the column titles. Taken out first:
  // rewriting the header would otherwise destroy it along with the old actions.
  const tools = $("#listTools");
  tools?.remove();
  head.innerHTML = `<div class="vh-icon">${icon}</div><div class="vh-txt"><div class="vh-title">${esc(title)}</div><div class="vh-sub">${esc(subtitle)}</div></div><div class="vh-actions">${actions}</div>`;
  if (tools) head.querySelector(".vh-actions").append(tools);
  applyIconOnly();
}

// ─── Sorting ───
let sortMode = "default";
function sortTracks(list) {
  const c = (a, b, k) => String(a[k] || "").localeCompare(String(b[k] || ""), undefined, { sensitivity: "base" });
  switch (sortMode) {
    case "title": return list.sort((a, b) => c(a, b, "title"));
    case "title-desc": return list.sort((a, b) => c(b, a, "title"));
    case "artist": return list.sort((a, b) => c(a, b, "artist") || c(a, b, "album") || c(a, b, "title"));
    case "album": return list.sort((a, b) => c(a, b, "album") || c(a, b, "title"));
    case "dur": return list.sort((a, b) => (a.duration_secs || 0) - (b.duration_secs || 0));
    case "dur-desc": return list.sort((a, b) => (b.duration_secs || 0) - (a.duration_secs || 0));
    default: return list; // natural order (playlist / scan order)
  }
}

// ─── Track list ───
// ─── Pinned tracks (library + playlists) ───
// Pins live in settings under "pins": { lib: [paths], "pl:<id>": [paths] }.
// Pinned tracks float to the top of their view, in pin order, after sorting.
function pinContextKey() {
  if (active.type === "playlist") return "pl:" + active.id;
  if (active.type === "library") return "lib";
  return null;
}
function pinsFor(key) { const m = S().pins || {}; return Array.isArray(m[key]) ? m[key] : []; }
function setPins(key, arr) {
  const m = { ...(S().pins || {}) };
  if (arr.length) m[key] = arr; else delete m[key];
  SETTINGS.setSetting("pins", m);
}
let _pinSet = new Set();
function applyPins(list) {
  const key = pinContextKey();
  const order = key ? pinsFor(key) : [];
  _pinSet = new Set(order);
  if (!order.length) return list;
  const pos = new Map(order.map((p, i) => [p, i]));
  const pinned = list.filter(t => pos.has(t.path)).sort((a, b) => pos.get(a.path) - pos.get(b.path));
  return pinned.length ? [...pinned, ...list.filter(t => !pos.has(t.path))] : list;
}

// ─── Drag-to-reorder (playlists only) ───
// A row can only be moved when the rendered order still mirrors the playlist's
// own `paths` order. Rather than testing sort/pins/search separately, we map
// every visible row back to a distinct index in pl.paths and require that map
// to be strictly increasing — one invariant that covers all three at once, and
// also survives two traps: openPlaylist drops unresolvable paths with
// .filter(Boolean) (so view index ≠ paths index), and allowDup lets the same
// path appear twice (so indexOf alone would move the wrong copy).
// The library is reorderable on the same terms as a playlist: its backing array
// is persisted whole by saveLibrary(), so moving an entry IS the saved order —
// no extra setting to keep in sync.
let _plSrc = null; // { kind: "playlist"|"library", id, idx: [srcIndexForViewRow0, ...] } | null

// One pass to bucket each path's positions, then O(1) per row. The previous
// form called paths.indexOf() per visible row: since `nextFrom` is keyed by path
// and paths are almost always unique, the search restarted from 0 every time —
// n²/2 comparisons (12.5M on a 5000-track library) on every showLibrary().
// Same semantics: consecutive duplicates take successive positions, and the
// mapping must stay strictly increasing or reordering is refused.
function _computeOrderMap(paths) {
  const pos = new Map();
  for (let i = 0; i < paths.length; i++) {
    let a = pos.get(paths[i]);
    if (!a) pos.set(paths[i], a = []);
    a.push(i);
  }
  const cursor = new Map();
  const idx = [];
  let prev = -1;
  for (const t of view) {
    const list = pos.get(t.path);
    if (!list) return null; // unmappable → no drag
    const c = cursor.get(t.path) || 0;
    if (c >= list.length) return null; // more visible copies than the source has
    const i = list[c];
    if (i <= prev) return null; // reordered (sorted/pinned/filtered) → no drag
    cursor.set(t.path, c + 1);
    idx.push(i);
    prev = i;
  }
  return idx;
}

function canReorder() {
  if (!_plSrc) return false;
  if (_plSrc.kind === "playlist") return active.type === "playlist" && _plSrc.id === active.id;
  return active.type === "library";
}

// Drag state. `from` is a VIEW index; it is translated through _plSrc.idx only
// at drop time, so the live re-slicing of the virtual list cannot invalidate it.
// Both indices are VIEW indices, never element references: a long list is
// virtualized, and auto-scrolling during a drag makes _virtSlice() rewrite the
// host's innerHTML, destroying every row — including the one being dragged.
// Indices survive that; DOM nodes do not. `view` itself is never mutated
// mid-drag, so an index stays valid for the whole gesture.
let _drag = null; // { from, overIdx, after }

function _clearDropMark() {
  document.querySelectorAll("#trackList .drop-before, #trackList .drop-after")
    .forEach(el => el.classList.remove("drop-before", "drop-after"));
}

function _rowByIdx(i) {
  return i == null ? null : document.querySelector(`#trackList .track[data-idx="${i}"]`);
}

// Re-apply the drag decorations after the virtual list has rebuilt its rows.
function _repaintDrag() {
  if (!_drag) return;
  _clearDropMark();
  _rowByIdx(_drag.from)?.classList.add("dragging");
  if (_drag.overIdx != null) _rowByIdx(_drag.overIdx)?.classList.add(_drag.after ? "drop-after" : "drop-before");
}

// Rows outside the rendered window do not exist in the DOM, so a long list can
// only be traversed by scrolling. Nudge the viewport while the pointer sits
// near an edge; the scroll handler re-slices and materialises the next rows.
function _dragAutoScroll(host, clientY) {
  const r = host.getBoundingClientRect();
  const EDGE = 60;
  let dy = 0;
  if (clientY < r.top + EDGE) dy = -Math.ceil((r.top + EDGE - clientY) / 3);
  else if (clientY > r.bottom - EDGE) dy = Math.ceil((clientY - (r.bottom - EDGE)) / 3);
  if (!dy) return;
  host.scrollTop += dy;
}

function wireReorder(host) {
  host.addEventListener("dragstart", (e) => {
    const row = e.target.closest(".track");
    if (!row || !canReorder()) return;
    _drag = { from: Number(row.dataset.idx), overIdx: null, after: false };
    row.classList.add("dragging");
    // Firefox refuses to start a drag unless some data is set.
    try { e.dataTransfer.setData("text/plain", row.dataset.path || ""); } catch {}
    e.dataTransfer.effectAllowed = "move";
  });

  host.addEventListener("dragover", (e) => {
    if (!_drag) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    _dragAutoScroll(host, e.clientY);
    const row = e.target.closest(".track");
    if (!row || row.classList.contains("dragging")) return;
    const idx = Number(row.dataset.idx);
    if (!Number.isInteger(idx)) return;
    const r = row.getBoundingClientRect();
    const after = e.clientY > r.top + r.height / 2;
    if (_drag.overIdx === idx && _drag.after === after) return;
    _clearDropMark();
    _drag.overIdx = idx; _drag.after = after;
    row.classList.add(after ? "drop-after" : "drop-before");
  });

  host.addEventListener("drop", (e) => {
    if (!_drag) return;
    e.preventDefault();
    const from = _drag.from, after = _drag.after, overIdx = _drag.overIdx;
    _endDrag();
    if (overIdx == null || !canReorder()) return;
    if (!Number.isInteger(overIdx) || overIdx === from) return;

    const map = _plSrc.idx;
    const realFrom = map[from];
    const anchor = map[overIdx];
    if (realFrom === undefined || anchor === undefined) return;
    // reorderPlaylist splices the item OUT first, so every index above it
    // shifts down by one. Compensate before choosing the insertion point.
    const beforeAnchor = realFrom < anchor ? anchor - 1 : anchor;
    const to = after ? beforeAnchor + 1 : beforeAnchor;
    if (to === realFrom) return;
    if (_plSrc.kind === "playlist") {
      PL.reorderPlaylist(active.id, realFrom, to);
      openPlaylist(active.id);
    } else {
      // Same splice-out-then-in semantics as reorderPlaylist, so the index
      // maths above holds for both.
      const [moved] = library.splice(realFrom, 1);
      if (moved === undefined) return;
      library.splice(to, 0, moved);
      saveLibrary();
      showLibrary();
    }
  });

  // dragend fires on the SOURCE row, so a re-slice that removed it would leave
  // the gesture state stuck (stale drop marks, next click misread as a drag).
  // Listen on the document instead — that fires regardless of what happened to
  // the row, including when the drag is cancelled with Escape or dropped
  // outside the list.
  document.addEventListener("dragend", _endDrag);
  document.addEventListener("drop", (e) => { if (_drag) { e.preventDefault(); _endDrag(); } });
}

function _endDrag() {
  _clearDropMark();
  document.querySelectorAll("#trackList .dragging").forEach(el => el.classList.remove("dragging"));
  _drag = null;
}

function _rowHtml(t, i, nowPath) {
  const isNow = nowPath === t.path;
  const blk = isBlocked(t.path);
  const pin = _pinSet.has(t.path);
  return `<div class="track ${isNow ? "playing" : ""} ${selected.has(t.path) ? "selected" : ""} ${blk ? "blocked" : ""} ${pin ? "pinned" : ""}"${canReorder() ? ' draggable="true"' : ""} data-path="${esc(t.path)}" data-idx="${i}">
    <div class="tk-idx">${pin ? `<span class="idx-num idx-pin">${IC.pin}</span>` : `<span class="idx-num">${i + 1}</span>`}<span class="idx-play">${IC.play}</span></div>
    ${artCell(t)}
    <div class="meta"><div class="t">${blk ? `<span class="net-pill dead" title="Blocked — unblock it to play">${IC.slash}</span>` : ""}<span class="tt">${esc(t.title)}</span>${netBadge(t.path)}</div><div class="s">${esc(t.artist)}</div></div>
    <div class="album">${esc(t.album)}</div>
    <span class="dur">${fmtDur(t.duration_secs)}</span>
    <button class="more" title="More" data-more="${i}">${IC.dots}</button>
  </div>`;
}

// ─── Virtualized list ───
// Rendering 1800+ rows at once made fast scrolling collapse to a few fps:
// every frame laid out and painted the entire list. Long lists render ONLY
// the on-screen window (± VIRT_BUF rows) between two spacer divs, re-sliced
// on scroll inside a rAF. Delegation, selection, playing-row and lazy covers
// all operate on the rendered rows, so they keep working unchanged.
const VIRT_MIN = 250, VIRT_BUF = 30, VIRT_SLACK = 8;
let _virt = null; // { rowH, start, end, raf }
function _virtSlice() {
  const v = _virt; if (!v) return;
  const host = $("#trackList");
  let padTop = $("#virtTop"), padBot = $("#virtBot"), rowsCont = $("#virtRows");
  if (!padTop || !padBot || !rowsCont) {
    // The view was replaced by a non-list view (YouTube grid, feed, artist…)
    // without clearing _virt. Rebuilding spacers here would WIPE that view —
    // the "everything vanishes on scroll" class of bugs. Drop the state instead.
    _virt = null; return;
  }
  const top = host.scrollTop, vh = host.clientHeight || 600;
  const vpStart = Math.floor(top / v.rowH);
  const vpEnd = Math.ceil((top + vh) / v.rowH);
  // Hysteresis: the rendered slice is VIRT_BUF rows wider than the viewport
  // on each side, and is only rebuilt once the viewport gets within
  // VIRT_SLACK rows of its edge — not on every scrolled pixel.
  if (v.start >= 0) {
    const safeLo = v.start === 0 ? 0 : v.start + VIRT_SLACK;
    const safeHi = v.end >= view.length ? view.length : v.end - VIRT_SLACK;
    if (vpStart >= safeLo && vpEnd <= safeHi) return; // comfortably inside
  }
  const start = Math.max(0, vpStart - VIRT_BUF);
  const end = Math.min(view.length, vpEnd + VIRT_BUF);
  if (start === v.start && end === v.end) return;

  v.start = start; v.end = end;
  const nowPath = curIndex >= 0 ? queue[curIndex] : null;

  // The two spacers always sum with the rendered rows to view.length * rowH, so
  // row N sits at N * rowH no matter which window is mounted. Re-slicing moves
  // nothing, and scrollTop must therefore be left ALONE here. An earlier
  // revision added a `scrollTop += (start - prevStart) * rowH` compensation to
  // undo the jump caused by the browser's own scroll anchoring; that treated the
  // symptom and introduced its own — up to VIRT_BUF rows of unrequested travel,
  // which a scrollbar drag then fought, snapping the view back on every small
  // move. Anchoring is now off (overflow-anchor: none on .tracklist) and no
  // compensation belongs here.
  padTop.style.height = `${start * v.rowH}px`;
  padBot.style.height = `${Math.max(0, view.length - end) * v.rowH}px`;
  rowsCont.innerHTML = view.slice(start, end).map((t, k) => _rowHtml(t, start + k, nowPath)).join("");

  // Artwork is deliberately NOT done here. hydrateCovers + proxyCovers each walk
  // the list with querySelectorAll and run a regex over every mounted row; at
  // ~90 rows that is hundreds of nodes touched per re-slice, and a re-slice
  // fires every few rows of scrolling — which is exactly the stutter. Nothing
  // about artwork is urgent, and slices flown past during a fast scroll never
  // need it at all, so it is deferred and coalesced (see scheduleArtwork).
  scheduleArtwork();
  // Drag decorations DO stay synchronous: the rows carrying them were just
  // destroyed, and a frame without them makes the drop target flicker.
  _repaintDrag();
}

// Coalesces artwork work out of the scroll path. Repeated calls collapse into
// one, run when the browser is idle — or after a short delay where
// requestIdleCallback is missing (older WebKitGTK, the Android WebView).
let _artTimer = 0, _artIdle = 0;
function scheduleArtwork() {
  const run = () => {
    _artTimer = 0; _artIdle = 0;
    const host = $("#trackList");
    if (!host) return;
    hydrateCovers();
    // Scoped to the mounted rows rather than the whole host: the spacers carry
    // no artwork, and the narrower scope is one less subtree to walk.
    proxyCovers($("#virtRows") || host);
  };
  if (typeof requestIdleCallback === "function") {
    if (_artIdle) cancelIdleCallback(_artIdle);
    _artIdle = requestIdleCallback(run, { timeout: 300 });
  } else {
    clearTimeout(_artTimer);
    _artTimer = setTimeout(run, 120);
  }
}

// The column headers and the sort row belong to the track list: both must
// vanish together for views that are not a track list (YouTube card grids,
// playlist-detail panes, empty states), or the sorter floats over unrelated UI.
function showListChrome(on) {
  $("#listHead").style.display = on ? "" : "none";
  const t = $("#listTools");
  if (t) t.style.display = on && !t.hidden ? "" : "none";
}

function renderTracks(list, presorted = false) {
  const src = filterBlocked(list);
  view = applyPins(presorted ? [...src] : sortTracks([...src]));
  list = view;
  // Decide up front whether these rows are drag-reorderable: _rowHtml reads it
  // while building the markup, so it has to be settled before we render.
  // A filtered view is excluded on purpose — dropping between two visible rows
  // when hidden rows sit between them puts the track somewhere the user cannot
  // see, which reads as a bug even though the index maths is right.
  _plSrc = null;
  if (!$("#search").value.trim()) {
    if (active.type === "playlist") {
      const pl = PL.getPlaylists().find(p => p.id === active.id);
      // Hidden not-downloaded entries filter this view just as the search box
      // does, so reordering is off here for the same reason: _computeOrderMap
      // would still resolve every row, but a drop between two visible rows
      // lands the track on the far side of entries the user cannot see.
      const complete = pl && view.length === pl.paths.length;
      const idx = complete ? _computeOrderMap(pl.paths) : null;
      if (idx) _plSrc = { kind: "playlist", id: active.id, idx };
    } else if (active.type === "library") {
      const idx = _computeOrderMap(library.map(t => t.path));
      if (idx) _plSrc = { kind: "library", id: "", idx };
    }
  }
  updateCount();
  const host = $("#trackList");
  host.classList.remove("yt-grid"); // leave mini-YouTube card mode
  showListChrome(!!list.length);
  _virt = null;
  if (!list.length) { host.innerHTML = `<div class="empty"><div class="empty-ico">${IC.music}</div>Nothing here yet.</div>`; return; }
  const nowPath = curIndex >= 0 ? queue[curIndex] : null;
  // Online results keep the full render: separators/playlist cards are
  // injected between rows there and the list is small anyway.
  const savedTop = host.scrollTop;
  if (list.length >= VIRT_MIN && active.type !== "online") {
    const estPitch = _virt?.rowH || 56;
    host.innerHTML = `<div id="virtTop" class="virt-pad"></div><div id="virtRows">${list.slice(0, 2).map((t, i) => _rowHtml(t, i, nowPath)).join("")}</div><div id="virtBot" class="virt-pad" style="height:${Math.max(0, list.length - 2) * estPitch}px"></div>`;
    const rows = host.querySelectorAll(".track");
    const pitch = rows.length > 1
      ? rows[1].offsetTop - rows[0].offsetTop
      : (rows[0]?.offsetHeight || 56);
    _virt = { rowH: Math.max(24, pitch), start: -1, end: -1, raf: 0 };
    if (savedTop > 0) host.scrollTop = savedTop;
    _virtSlice();
    if (savedTop > 0 && Math.abs(host.scrollTop - savedTop) > 1) host.scrollTop = savedTop;
  } else {
    host.innerHTML = list.map((t, i) => _rowHtml(t, i, nowPath)).join("");
    if (savedTop > 0) host.scrollTop = savedTop;
  }

  // Rows use event delegation (wired once in init) — attaching thousands of
  // per-row listeners on every render made big libraries stutter.
  updatePlayingRow();
  hydrateCovers();
  proxyCovers(host);
}

const playsOnSingleClick = () => IS_TOUCH || S().trackClick !== "double";
function wireTrackList() {
  const host = $("#trackList");
  // Virtualized lists re-slice their window on scroll (one rAF max in flight).
  host.addEventListener("scroll", () => {
    if (!_virt || _virt.raf) return; // _virtSlice() itself drops _virt if the view is gone
    _virt.raf = requestAnimationFrame(() => { if (_virt) { _virt.raf = 0; _virtSlice(); } });
  }, { passive: true });
  wireReorder(host);
  host.addEventListener("click", (e) => {
    const playBtn = e.target.closest("[data-play]");
    if (playBtn) { e.stopPropagation(); playInScope(rowIdx(playBtn, playBtn.dataset.play)); return; }
    const more = e.target.closest("[data-more]");
    if (more) {
      e.stopPropagation();
      const idx = rowIdx(more, more.dataset.more);
      ensureSelected(more.closest(".track")?.dataset.path || view[idx]?.path, idx);
      const r = more.getBoundingClientRect();
      openContextMenu(r.left, r.bottom);
      return;
    }
    const row = e.target.closest(".track");
    if (row) {
      const idx = rowIdx(row, row.dataset.idx);
      // Touch always plays on tap (long-press opens the menu, below). Desktop
      // follows Settings → Playback: one click by default, or double-click.
      // Ctrl/Shift+click keep selecting several tracks in both modes.
      if (playsOnSingleClick() && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
        if (e.detail > 1) return; // the 2nd click of a double-click must not restart the track
        if (!IS_TOUCH) rowClick(e, idx, row.dataset.path); // keeps the Shift+click anchor
        playInScope(idx);
        return;
      }
      rowClick(e, idx, row.dataset.path);
    }
  });
  host.addEventListener("dblclick", (e) => {
    if (playsOnSingleClick()) return; // the first click already started it
    if (e.target.closest("[data-more]")) return;
    const row = e.target.closest(".track");
    if (row) playInScope(rowIdx(row, row.dataset.idx));
  });
  host.addEventListener("contextmenu", (e) => {
    const row = e.target.closest(".track");
    if (!row) return;
    e.preventDefault();
    ensureSelected(row.dataset.path, Number(row.dataset.idx));
    openContextMenu(e.clientX, e.clientY);
  });
}

// Cheap in-place update of the "now playing" row highlight — avoids re-rendering
// the whole list (1000+ rows) on every track change or play/pause.
function updatePlayingRow() {
  const nowPath = curIndex >= 0 ? queue[curIndex] : null;
  document.querySelectorAll("#trackList .track").forEach(el => el.classList.toggle("playing", el.dataset.path === nowPath));
  document.body.classList.toggle("paused", !playing);
}

function updateCount() {
  // Only the selection count is shown. The permanent "N tracks" readout was
  // redundant with the per-view subtitle and just crowded the search bar.
  const n = selected.size;
  $("#count").textContent = n ? `${n} selected` : "";
}
function refreshSelectionUI() {
  document.querySelectorAll("#trackList .track").forEach(el => el.classList.toggle("selected", selected.has(el.dataset.path)));
  updateCount();
}

// ─── Selection ───
function rowClick(e, idx, path) {
  if (e.ctrlKey || e.metaKey) { if (selected.has(path)) selected.delete(path); else selected.add(path); anchorIdx = idx; }
  else if (e.shiftKey && anchorIdx >= 0) { const a = Math.min(anchorIdx, idx), b = Math.max(anchorIdx, idx); selected.clear(); for (let i = a; i <= b; i++) if (view[i]) selected.add(view[i].path); }
  else {
    selected.clear(); selected.add(path); anchorIdx = idx;
    // Warm up the stream URL so a double-click play is near-instant.
    if (isOnline(path) && IS_NATIVE) invoke("prefetch_stream", { id: ytId(path) }).catch(() => {});
  }
  refreshSelectionUI();
}
function ensureSelected(path, idx) { if (path && !selected.has(path)) { selected.clear(); selected.add(path); anchorIdx = idx; refreshSelectionUI(); } }

// Resolve a click back to its index in `view`. data-idx/-play/-more are stamped
// at render time and CAN go stale — a section rendered with placeholder indices
// that no reindex pass reaches keeps pointing at view[0]. The row's own
// data-path is the ground truth, so it wins whenever the two disagree; the
// attribute is only a fast path (and the fallback for grids drawn outside
// `view`). Without this, a ⋮ on a stale card opened the context menu on someone
// else's track — and "Download track locally" queued that other track.
function rowIdx(el, attr) {
  const i = Number(attr);
  const path = el?.closest?.(".track")?.dataset.path;
  if (!path) return i;
  if (view[i] && view[i].path === path) return i;
  const j = view.findIndex(x => x.path === path);
  return j >= 0 ? j : i;
}

// ─── Context menu ───
// The on-disk file backing a selected path (the path itself if it's local, or
// its downloaded twin for an online path), plus the videoId if any.
function localFileFor(p) { return isOnline(p) ? libraryLocalFor(ytId(p)) : p; }
function isStreamTrack(p) { return isOnline(p) && !localFileFor(p); }

// ─── Canonical track identity (the "route": one song = one row) ─────────
// Duplicates exist because every insert deduped by the `path` STRING, so the
// same song stored as "yt:<id>" AND as a local mp3 landed as two rows. Identity
// is musical, not path-based: a YouTube id when any exists, else a normalized
// title|artist|duration key (suffixes/punctuation stripped so "X (Official
// Video)" matches "X", and ±2s duration tolerance for yt-dlp vs ID3 tags).
function trackKey(t) {
  if (!t) return "";
  const vid = videoIdOf(t.path) || t.videoId || t.id || null;
  if (vid) return "yt:" + vid;
  const norm = s => String(s || "").toLowerCase()
    .replace(/\s*[\(\[][^\)\]]*(official|video|audio|lyric|lyrics|hd|mv|visualizer|feat\.?|ft\.?)[^\)\]]*[\)\]]/gi, " ")
    .replace(/[^\p{L}\p{N} ]/gu, "").replace(/\s+/g, " ").trim();
  const title = norm(t.title), artist = norm(t.artist);
  if (!title || title === "unknown") return "";
  const dur = Math.round((Number(t.duration_secs) || 0) / 2);
  // A zero duration means UNKNOWN, not "0 seconds". Untagged rips all report 0
  // and "Unknown Artist" (see read_track's error branch), so with a shared
  // filename stem two unrelated files collided on one key — and saveLibrary
  // deletes the loser. No duration, no identity claim: return "" (unkeyable),
  // which saveLibrary already keeps as-is.
  if (!dur) return "";
  // Album included: without it, two DIFFERENT songs that share title + artist +
  // duration silently deleted each other — an "Intro" on two albums by the same
  // artist, or a studio and a live take within the ±2 s tolerance.
  const album = norm(t.album);
  return `ta:${title}|${artist}|${album}|${dur}`;
}
// Richer entry wins when two rows share a key: prefer one with a real local
// file, then metadata completeness (thumbnail + duration), as rank score.
function trackRichness(t) {
  if (!t) return 0;
  return (localFileFor(t.path) && !isOnline(t.path) ? 100 : 0)
       + (t.thumbnail ? 4 : 0) + (t.duration_secs ? 2 : 0) + (t.album && t.album !== "YouTube" ? 1 : 0);
}

// Validated-local cache: the library list is a CACHE that goes stale when a file
// is deleted / moved / half-written outside the app. `_localOk` is the single
// source of truth: null = probing, true = a real file on disk, absent = known-bad
// → libraryLocalFor falls through to the next candidate.
const _localOk = new Map();
const _localIdx = { built: false, byId: new Map() }; // videoId → paths[] (O(1) look-up)
let _pruneQ = new Set(); let _pruneT = null;
// Batched: a burst of missing files (library clean-up) used to do ONE filter +
// disc write + full refreshView per ghost, freezing the UI for seconds.
function _pruneRemove(path) { _pruneQ.add(path); _schedulePrune(); }
function _schedulePrune() {
  if (_pruneT) return;
  _pruneT = setTimeout(() => {
    _pruneT = null;
    if (!_pruneQ.size) return;
    const dead = _pruneQ; _pruneQ = new Set();
    const before = library.length;
    library = library.filter(x => !dead.has(x.path));
    if (library.length !== before) saveLibrary();
    if (["library", "playlist", "online", "history", "stats"].includes(active.type)) refreshView(); // ONE redraw for the whole burst
  }, 250);
}
// Bounded probe pool: hundreds of fs_exists at launch saturated Tauri IPC and
// starved the webview (the 1-FPS freeze). Queue them, run only a few at a time.
const PROBE_PARALLEL = 4; let _probeActive = 0; const _probeQ = [];
function probeLocal(path) {
  if (!IS_NATIVE || _localOk.has(path)) return;
  _localOk.set(path, null);
  _probeQ.push(path); _pumpProbes();
}
function _pumpProbes() {
  while (_probeActive < PROBE_PARALLEL && _probeQ.length) {
    const path = _probeQ.shift(); _probeActive++;
    // fs_exists is tri-state: 1 there, 0 gone, -1 could not tell. Pruning on
    // anything but a definite 0 deleted the whole library whenever the download
    // folder was momentarily unavailable (drive asleep, permission lapsed, file
    // locked mid-write). On -1 just forget the cached answer and re-probe later.
    invoke("fs_exists", { path }).then(st => {
      if (st === 1 || st === true) _localOk.set(path, true);
      else if (st === 0 || st === false) { _localOk.delete(path); _pruneRemove(path); }
      else _localOk.delete(path);
    }).catch(() => _localOk.delete(path))
      .finally(() => { _probeActive--; _pumpProbes(); });
  }
}
// videoId → [local paths] index, so libraryLocalFor is O(#candidates), not
// O(library) with a regex per entry × per rendered row (~the big launch cost).
// Indexes EVERY [11-char] tag in the filename, not just the trailing one, so the
// index is a strict superset of what the old whole-library `path.includes(tag)`
// fallback could find — which is what lets that fallback go away. It used to run
// on every miss, i.e. for every online track with no local copy (the normal
// case), scanning the whole library each time: on a 5000-track library a single
// "open Library" spent hundreds of ms in it before drawing a row.
// Deliberately scoped to the BASENAME: matching the full path is what let a
// folder called "[Discography]" masquerade as a video id.
const VID_TAG_G = /\[([A-Za-z0-9_-]{11})\]/g;
function _rebuildLocalIdx() {
  _localIdx.byId.clear();
  for (const x of library) {
    if (isOnline(x.path)) continue;
    const ids = new Set();
    if (x.id) ids.add(x.id);
    if (x.videoId) ids.add(x.videoId);
    const base = String(x.path).split(/[\\/]/).pop() || "";
    for (const m of base.matchAll(VID_TAG_G)) ids.add(m[1]);
    for (const id of ids) {
      let a = _localIdx.byId.get(id);
      if (!a) _localIdx.byId.set(id, a = []);
      a.push(x.path);
    }
  }
  _localIdx.built = true;
}

function nLocalPaths(paths) { let n = 0; for (const p of paths) if (localFileFor(p)) n++; return n; }

// Storage-state badge — the single place that decides which glyph and colour a
// path gets, so the same symbol never means two things in two views.
//
// A plain local file gets NO badge on purpose: it is the normal case, and
// tagging 1600 rows with a green pill would turn the signal into wallpaper.
// Only what needs the network, or what is broken, is marked.
function netBadge(path, cls = "") {
  if (!isOnline(path)) return "";
  if (dlBlock[ytId(path)]) return `<span class="net-pill dead ${cls}" title="Unavailable at the source — cannot be downloaded or streamed">${IC.cloudOff}</span>`;
  if (localFileFor(path)) return `<span class="net-pill local ${cls}" title="From YouTube, saved locally — plays offline">${IC.drive}</span>`;
  return `<span class="net-pill ${cls}" title="Online — streamed, no local file">${IC.cloud}</span>`;
}

// Same idea for a whole set of paths: one pill summarising how much of a
// playlist actually lives on disk.
function netSummary(paths) {
  const online = paths.filter(p => isStreamTrack(p) && !dlBlock[ytId(p)]).length;
  const dead = paths.filter(p => isStreamTrack(p) && dlBlock[ytId(p)]).length;
  if (dead) return `<span class="net-pill dead wide" title="${dead} track${dead === 1 ? "" : "s"} unavailable at the source">${IC.cloudOff}${dead}</span>`;
  if (online) return `<span class="net-pill wide" title="${online} track${online === 1 ? "" : "s"} streamed — not saved locally">${IC.cloud}${online}</span>`;
  if (paths.length) return `<span class="net-pill local" title="Every track is saved locally — plays offline">${IC.drive}</span>`;
  return "";
}
// What is ACTUALLY still downloadable: online, with no local file already
// present, and not already known unavailable (dlBlock). Counting raw `yt:`
// paths advertised "20 mp3" where half were already on disk or permanently
// gone — a counter that lied on every launch.
function downloadablePaths(paths) {
  return paths.filter(p => isStreamTrack(p) && !dlBlock[ytId(p)]);
}
// The [videoId] tag is part of the FILENAME that yt-dlp writes ("Title [id].mp3"),
// so it must be matched there and nowhere else. Unanchored, this matched any
// folder in the path whose name happened to be 11 of [A-Za-z0-9_-] inside
// brackets — and "[Discography]", "[Compilation]", "[Soundtracks]",
// "[Collections]" are all exactly 11 characters. Every file under such a folder
// then shared one fake video id, so trackKey collapsed the entire discography to
// a single song and saveLibrary DELETED the rest. It also poisoned blocking
// (block one track, hide the folder) and the suppression filter.
const VID_TAG = /\[([A-Za-z0-9_-]{11})\](?:\.[A-Za-z0-9]+)?$/;
function videoIdOf(p) {
  if (isOnline(p)) return ytId(p);
  const base = String(p).split(/[\\/]/).pop() || "";
  const m = base.match(VID_TAG);
  return m ? m[1] : null;
}
// Delete the on-disk files for these paths. Remaining playlist references are
// reverted to the online stream (via [videoId]) so nothing dangles and the
// track stays playable where it was.
// A file already gone from disk (moved or deleted outside the app) is deleted:
// treating it as a failure kept its dead row in the library forever. Only a
// definite "not there" counts — an unreadable drive (-1) still fails.
async function deleteLocalFile(path) {
  try { await invoke("delete_file", { path }); }
  catch (error) {
    let state = -1;
    try { state = await invoke("fs_exists", { path }); } catch {}
    if (state !== 0 && state !== false) throw error;
  }
}
async function deleteLocalFiles(paths) {
  let removed = 0;
  for (const p of paths) {
    const file = localFileFor(p);
    if (!file) continue;
    try { await deleteLocalFile(file); }
    catch (e) { console.error("[delete]", file, e); flash(`Couldn't delete a file: ${e}`); continue; }
    removed++;
    const vid = videoIdOf(p);
    const t = library.find(x => x.path === file);
    if (vid) {
      dlDeclined.delete(vid); // an explicit delete supersedes a past "decline"
      const online = "yt:" + vid;
      if (!onlineIndex.has(online)) onlineIndex.set(online, { path: online, title: t?.title || baseName(file), artist: t?.artist || "Unknown Artist", album: "YouTube", duration_secs: t?.duration_secs || 0, gain: 1, thumbnail: t?.thumbnail || "" });
      PL.replacePath(file, online); // keep it in playlists, now as a stream
      if (isOnline(p)) suppressedSet.add(vid); // never offer this download again
    }
    library = library.filter(x => x.path !== file);
  }
  if (removed) { await saveLibrary(); await saveOnline(); saveSuppressed(); }
  return removed;
}

function openContextMenu(x, y) {
  const paths = [...selected]; if (!paths.length) return;
  const menu = $("#ctxMenu");
  const pls = PL.getPlaylists();
  const nOnline = paths.filter(isOnline).length;
  const inPlaylist = active.type === "playlist";
  const inLibrary = active.type === "library";
  const nLocal = paths.map(localFileFor).filter(Boolean).length;
  const nsfx = paths.length > 1 ? paths.length + " tracks" : "track";
  menu.innerHTML =
    `<div class="ctx-item" data-play="1">${ic(IC.play)}Play</div>` +
    (nOnline ? `<div class="ctx-item" data-dl="1">${ic(IC.save)}Download ${nOnline > 1 ? nOnline + " tracks" : "track"} locally</div>` : "") +
    (paths.length === 1 ? `<div class="ctx-item" data-lyrics="1">${ic(IC.list)}Find lyrics / subtitles</div><div class="ctx-item" data-alt="1">${ic(IC.refresh)}Find public alternative source</div>` : "") +
    (paths.length === 1 && localFileFor(paths[0]) && !IS_ANDROID ? `<div class="ctx-item" data-reveal="1">${ic(IC.folder)}Open file location</div>` : "") +
    (nLocal && !IS_ANDROID ? `<div class="ctx-item" data-move="1">${ic(IC.folder)}Move local file${nLocal > 1 ? "s" : ""}…</div>` : "") +
    // ── removal / deletion ──
    // An online track in the library has no local file to delete and no playlist
    // to leave, so without this there would be no way to get rid of one — and
    // they arrive on their own now, adopted from playlists.
    ((inPlaylist || nLocal || (inLibrary && nOnline)) ? `<div class="ctx-sep"></div>` : "") +
    (inLibrary && nOnline ? `<div class="ctx-item" data-rm="lib">${ic(IC.minus)}Remove ${nOnline > 1 ? nOnline + " online tracks" : "online track"} from library</div>` : "") +
    (inPlaylist ? `<div class="ctx-item" data-rm="pl">${ic(IC.minus)}Remove from this playlist</div>` : "") +
    (nLocal ? `<div class="ctx-item ctx-danger" data-rm="local">${ic(IC.trash)}Delete local file${nLocal > 1 ? "s" : ""}${inPlaylist ? " (keep in playlist)" : ""}</div>` : "") +
    (inPlaylist && nLocal ? `<div class="ctx-item ctx-danger" data-rm="both">${ic(IC.trash)}Remove from playlist + delete local</div>` : "") +
    // ── block / unblock ──
    `<div class="ctx-sep"></div>` +
    (paths.every(isBlocked)
      ? `<div class="ctx-item" data-block="off">${ic(IC.play)}Unblock ${nsfx}</div>`
      : `<div class="ctx-item" data-block="on">${ic(IC.slash)}Block ${nsfx} (hide + can't play)</div>`) +
    // ── pin to top (library + playlist views) ──
    (pinContextKey()
      ? (paths.every(p => pinsFor(pinContextKey()).includes(p))
        ? `<div class="ctx-item" data-pin="off">${ic(IC.pin)}Unpin ${nsfx}</div>`
        : `<div class="ctx-item" data-pin="on">${ic(IC.pin)}Pin ${nsfx} to top</div>`)
      : "") +
    `<div class="ctx-sep"></div>` +
    `<div class="ctx-label">Add ${nsfx} to</div>` +
    pls.map(p => `<div class="ctx-item" data-add="${p.id}">${ic(IC.note)}${esc(p.name)}</div>`).join("") +
    `<div class="ctx-item" data-add="__new">${ic(IC.plus)}New playlist…</div>`;
  placeCtx(menu, x, y);
  menu.querySelector("[data-dl]")?.addEventListener("click", () => { downloadTracks(paths.filter(isOnline), true); closeCtx(); });
  menu.querySelector("[data-play]")?.addEventListener("click", () => { const i = view.findIndex(t => t.path === paths[0]); if (i >= 0) playInScope(i); closeCtx(); });
  menu.querySelector("[data-lyrics]")?.addEventListener("click", () => { const path = paths[0], track = trackByPath(path) || ensureOnlineTrack(path); closeCtx(); lyricsState.path = path; void lookupLyrics(track, path, { manual: true, show: true }); });
  menu.querySelector("[data-alt]")?.addEventListener("click", () => { const path = paths[0]; closeCtx(); void findAlternativeSource(path, { manual: true }); });
  menu.querySelector("[data-reveal]")?.addEventListener("click", () => { revealPath(localFileFor(paths[0])); closeCtx(); });
  menu.querySelector("[data-move]")?.addEventListener("click", () => { closeCtx(); void moveLocalFiles(paths, inPlaylist ? active.id : ""); });
  menu.querySelector("[data-block]")?.addEventListener("click", (e) => {
    const on = e.currentTarget.dataset.block === "on";
    closeCtx();
    setBlocked(paths, on);
    // If a currently-playing track just got blocked, skip past it.
    if (on && curIndex >= 0 && paths.includes(queue[curIndex])) next();
    selected.clear(); refreshView();
    flash(on ? `Blocked ${nsfx}` : `Unblocked ${nsfx}`);
  });

  menu.querySelector("[data-pin]")?.addEventListener("click", (e) => {
    const on = e.currentTarget.dataset.pin === "on";
    const key = pinContextKey();
    closeCtx();
    if (!key) return;
    const cur = pinsFor(key);
    setPins(key, on ? [...paths.filter(p => !cur.includes(p)), ...cur] : cur.filter(p => !paths.includes(p)));
    selected.clear(); refreshView();
    flash(on ? `Pinned ${nsfx} to top` : `Unpinned ${nsfx}`);
  });

  menu.querySelector('[data-rm="lib"]')?.addEventListener("click", async () => {
    closeCtx();
    const online = paths.filter(isOnline);
    // A track still referenced by a playlist would simply be re-adopted the
    // next time the library is opened, so say that instead of pretending.
    const stillLinked = online.filter(p => PL.getPlaylists().some(pl => pl.paths.includes(p)));
    if (stillLinked.length && !await askConfirm(
      `Remove ${online.length > 1 ? online.length + " online tracks" : "this online track"} from your library?`,
      `${stillLinked.length === online.length ? "They are" : `${stillLinked.length} of them are`} still in a playlist, so ${stillLinked.length > 1 ? "they" : "it"} will come back the next time you open your library. Remove ${stillLinked.length > 1 ? "them" : "it"} from the playlist too to keep ${stillLinked.length > 1 ? "them" : "it"} out.`,
      "Remove")) return;
    const drop = new Set(online);
    library = library.filter(t => !drop.has(t.path));
    selected.clear();
    await saveLibrary();
    showLibrary();
    flash(`Removed ${online.length > 1 ? online.length + " online tracks" : "1 online track"} from library`);
  });
  menu.querySelector('[data-rm="pl"]')?.addEventListener("click", () => {
    closeCtx();
    for (const p of paths) PL.removeFromPlaylist(active.id, p);
    saveOnline(); renderPlaylists(); openPlaylist(active.id);
    flash(`Removed ${nsfx} from playlist`);
  });
  menu.querySelector('[data-rm="local"]')?.addEventListener("click", async () => {
    closeCtx();
    if (!await askConfirm(`Delete ${nLocal} local file${nLocal > 1 ? "s" : ""} from disk?`, "The track stays in your playlists (played from YouTube again).", "Delete")) return;
    const n = await deleteLocalFiles(paths);
    renderPlaylists(); refreshView(); if (n) flash(`Deleted ${n} local file${n > 1 ? "s" : ""}`);
  });
  menu.querySelector('[data-rm="both"]')?.addEventListener("click", async () => {
    closeCtx();
    if (!await askConfirm("Remove from playlist and delete the local file?", "This removes the track from this playlist and erases the file from disk.", "Delete")) return;
    for (const p of paths) PL.removeFromPlaylist(active.id, p);
    const n = await deleteLocalFiles(paths);
    // deleteLocalFiles reverted others to stream; also unlink those from THIS playlist.
    for (const p of paths) { const v = videoIdOf(p); if (v) PL.removeFromPlaylist(active.id, "yt:" + v); }
    saveOnline(); renderPlaylists(); refreshView();
    flash(`Removed ${nsfx}${n ? ` and deleted ${n} file${n > 1 ? "s" : ""}` : ""}`);
  });

  menu.querySelectorAll("[data-add]").forEach(it => it.addEventListener("click", async () => {
    let id = it.dataset.add;
    const isNew = id === "__new";
    if (isNew) { closeCtx(); const playlist = await createPlaylistFlow(); if (!playlist) return; id = playlist.id; }
    else closeCtx();
    // Duplicate handling: if some are already in the target, ask add-again vs skip.
    let allowDup = false;
    const dups = isNew ? 0 : PL.countExisting(id, paths);
    if (dups > 0) {
      allowDup = await askConfirm(
        `${dups} of these ${paths.length === 1 ? "is" : "are"} already in the playlist`,
        "Add them again as duplicates? Choose Skip to add only the new ones.",
        "Add duplicates", "Skip duplicates");
      if (allowDup === null) return; // dialog dismissed
    }
    let n = 0; for (const p of paths) { const before = PL.countExisting(id, [p]); PL.addToPlaylist(id, p, allowDup); if (allowDup || !before) n++; }
    if (paths.some(isOnline)) saveOnline(); // keep online metadata across restarts
    const nm = PL.getPlaylists().find(p => p.id === id)?.name || "playlist";
    renderPlaylists();
    flash(n ? `Added ${n} track${n === 1 ? "" : "s"} to “${nm}”` : `Nothing added — already in “${nm}”`);
  }));
}
function closeCtx() { const m = $("#ctxMenu"); if (m && !m.hidden) { m.hidden = true; m.innerHTML = ""; } }

const _playlistAssetCache = new Map();
async function playlistAssetUrl(path) {
  if (!path) return "";
  if (/^(https?:|data:|blob:)/i.test(path)) return path;
  if (_playlistAssetCache.has(path)) return _playlistAssetCache.get(path);
  try {
    const url = await invoke("read_image", { path });
    _playlistAssetCache.set(path, url || "");
    return url || "";
  } catch (error) {
    console.warn("[playlist asset]", path, error);
    return "";
  }
}

async function pickPlaylistImage(title) {
  if (!IS_NATIVE || IS_ANDROID) { flash("Image selection needs the Windows app"); return ""; }
  try {
    return await T.core.invoke("plugin:dialog|open", { options: {
      directory: false, multiple: false, title,
      filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }],
    } }) || "";
  } catch (error) {
    console.error("[playlist image picker]", error);
    flash(`Could not select image: ${error}`);
    return "";
  }
}

let _plVisualDraft = null;
function playlistCoverMode(pl) { return pl.coverMode || (pl.image ? "custom" : "first"); }
function shortAssetPath(path, fallback) { return path ? baseName(path) : fallback; }
async function refreshPlaylistVisualPreview() {
  const draft = _plVisualDraft;
  if (!draft) return;
  $("#plVisualPreviewName").textContent = draft.name;
  $("#plImageOpacityValue").textContent = `${draft.imageOpacity}%`;
  $("#plCoverPath").textContent = shortAssetPath(draft.image, "Automatic");
  $("#plBannerPath").textContent = shortAssetPath(draft.bannerImage, "None");
  $("#plFollowPath").textContent = shortAssetPath(draft.followImage, "Default icon");
  $("#plLocalPath").textContent = shortAssetPath(draft.localImage, "Default icon");
  $("#plVisualFolder").textContent = draft.downloadDir || "Default Music Player folder";
  const preview = $("#plVisualPreview");
  const cover = $("#plVisualPreviewCover");
  const [bannerUrl, coverUrl] = await Promise.all([
    playlistAssetUrl(draft.bannerImage), playlistAssetUrl(draft.image),
  ]);
  if (_plVisualDraft !== draft) return;
  preview.style.setProperty("--preview-banner", bannerUrl ? `url("${String(bannerUrl).replace(/"/g, "%22")}")` : "none");
  preview.style.setProperty("--preview-opacity", String(draft.imageOpacity / 100));
  cover.style.backgroundImage = coverUrl ? `url("${String(coverUrl).replace(/"/g, "%22")}")` : "";
  cover.classList.toggle("has-cover", !!coverUrl);
}

function openPlaylistVisuals(id) {
  const pl = PL.getPlaylists().find(item => item.id === id);
  if (!pl) return;
  _plVisualDraft = {
    id, name: pl.name, image: pl.image || "", bannerImage: pl.bannerImage || "",
    followImage: pl.followImage || "", localImage: pl.localImage || "",
    coverMode: playlistCoverMode(pl), imageOpacity: Math.max(10, Math.min(100, Number(pl.imageOpacity) || 100)),
    downloadDir: pl.downloadDir || "",
  };
  $("#plVisualTitle").textContent = `${pl.name} · appearance`;
  $("#plCoverMode").value = _plVisualDraft.coverMode;
  $("#plImageOpacity").value = _plVisualDraft.imageOpacity;
  $("#plVisualModal").hidden = false;
  void refreshPlaylistVisualPreview();
}
function closePlaylistVisuals() { $("#plVisualModal").hidden = true; _plVisualDraft = null; }

async function applyPlaylistBanner(pl) {
  const head = $("#viewHead");
  if (!pl?.bannerImage) return;
  const url = await playlistAssetUrl(pl.bannerImage);
  if (!url || active.type !== "playlist" || active.id !== pl.id) return;
  head.style.setProperty("--playlist-banner-image", `url("${String(url).replace(/"/g, "%22")}")`);
  head.style.setProperty("--playlist-image-opacity", String((Number(pl.imageOpacity) || 100) / 100));
  head.classList.add("has-playlist-banner");
}

function placeCtx(menu, x, y) {
  menu.hidden = false;
  menu.style.left = Math.min(x, window.innerWidth - 224) + "px";
  menu.style.top = Math.min(y, window.innerHeight - Math.min(menu.offsetHeight + 8, 340)) + "px";
}

// Right-click menu for a sidebar playlist: everything you can do to it.
function openPlaylistCtx(x, y, id) {
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  const fw = followFor(id);
  const menu = $("#ctxMenu");
  // Everything that configures the playlist lives here; its header keeps only
  // what adds or removes songs (Save locally, Clean duplicates).
  menu.innerHTML =
    `<div class="ctx-item" data-a="open">${ic(IC.note)}Open</div>` +
    `<div class="ctx-item" data-a="rename">${ic(IC.pencil)}Rename…</div>` +
    `<div class="ctx-item" data-a="customize">${ic(IC.image)}Appearance (images, banner, icons)…</div>` +
    `<div class="ctx-item" data-a="cover">${ic(IC.image)}Set cover…</div>` +
    (pl.image ? `<div class="ctx-item" data-a="uncover">${ic(IC.x)}Remove cover</div>` : "") +
    `<div class="ctx-item" data-a="refresh">${ic(IC.refresh)}Refresh titles &amp; covers</div>` +
    `<div class="ctx-item" data-a="follow">${ic(IC.repeat)}${fw ? "Unfollow" : "Follow…"}</div>` +
    (fw ? `<div class="ctx-item" data-a="check">${ic(IC.search)}Check for new tracks now</div>` : "") +
    `<div class="ctx-item" data-a="folder">${ic(IC.folder)}${pl.downloadDir ? "Change mp3 folder…" : "Choose mp3 folder…"}</div>` +
    (pl.paths.some(localFileFor) ? `<div class="ctx-item" data-a="move">${ic(IC.folder)}Move local files…</div>` : "") +
    `<div class="ctx-sep"></div>` +
    `<div class="ctx-item ctx-danger" data-a="del">${ic(IC.trash)}Delete</div>`;
  placeCtx(menu, x, y);
  menu.querySelectorAll("[data-a]").forEach(it => it.addEventListener("click", async () => {
    const a = it.dataset.a;
    closeCtx();
    if (a === "open") openPlaylist(id);
    else if (a === "rename") {
      const name = await askText("Rename playlist", { value: pl.name, ok: "Rename" });
      if (name) { PL.renamePlaylist(id, name); renderPlaylists(); if (active.type === "playlist" && active.id === id) openPlaylist(id); }
    }
    else if (a === "customize") openPlaylistVisuals(id);
    else if (a === "cover") {
      const p = await pickPlaylistImage("Choose a cover image");
      if (p) { PL.setVisuals(id, { image: p, coverMode: "custom" }); renderPlaylists(); if (active.type === "playlist" && active.id === id) openPlaylist(id); flash("Cover set"); }
    }
    else if (a === "uncover") { PL.setVisuals(id, { image: "", coverMode: "first" }); renderPlaylists(); if (active.type === "playlist" && active.id === id) openPlaylist(id); flash("Cover removed"); }
    else if (a === "follow") { if (fw) unfollowPlaylist(id); else followPlaylistFlow(id); }
    else if (a === "refresh") { openPlaylist(id); await refreshActiveViewAction(); }
    else if (a === "check") {
      const f = followFor(id);
      if (!f) return;
      flash(`Checking “${f.title}”…`);
      const n = await checkFollow(f, true);
      saveFollows();
      if (n) { renderPlaylists(); if (active.type === "playlist" && active.id === id) openPlaylist(id); }
    }
    else if (a === "folder") { if (await choosePlaylistDirectory(id)) { renderPlaylists(); if (active.type === "playlist" && active.id === id) openPlaylist(id); flash("Playlist folder saved"); } }
    else if (a === "move") await moveLocalFiles(pl.paths, id);
    else if (a === "del") {
      if (await askConfirm("Delete this playlist?", `“${pl.name}” — its tracks stay in the library.`, "Delete")) {
        PL.deletePlaylist(id); renderPlaylists();
        if (active.type === "playlist" && active.id === id) showLibrary();
      }
    }
  }));
}

// Open a folder (or a file's containing folder) in the host file manager.
async function revealPath(path) {
  if (!IS_NATIVE || IS_ANDROID) { flash("Available only on desktop"); return; }
  if (!path) return;
  try { await invoke("open_path", { path }); }
  catch (e) { flash(`Could not open location: ${e}`); }
}

async function pickMusicDirectory(title, defaultPath = "") {
  if (!IS_NATIVE || IS_ANDROID) { flash("Folder selection needs the Windows app"); return ""; }
  try {
    let path = await T.core.invoke("plugin:dialog|open", { options: {
      directory: true, multiple: false, title, defaultPath: defaultPath || undefined,
    } });
    if (!path) return "";
    path = await invoke("canon_path", { path }).catch(() => path);
    await invoke("register_roots", { paths: [path] });
    return path;
  } catch (error) {
    flash(`Could not select folder: ${error}`);
    return "";
  }
}

async function createPlaylistFlow() {
  const choice = await askPlaylistName();
  if (!choice?.name) return null;
  let downloadDir = "";
  if (choice.saveLocally) {
    downloadDir = await pickMusicDirectory(`Choose where “${choice.name}” stores mp3 files`, S().downloadDir || "");
    if (!downloadDir) return null;
  }
  const playlist = PL.createPlaylist(choice.name, downloadDir);
  renderPlaylists();
  return playlist;
}

async function choosePlaylistDirectory(id, title = "Choose this playlist's mp3 folder") {
  const playlist = PL.getPlaylists().find(item => item.id === id);
  if (!playlist) return "";
  const path = await pickMusicDirectory(title, playlist.downloadDir || S().downloadDir || "");
  if (path) { PL.setDownloadDir(id, path); await PL.persist({ strict: true }); }
  return path;
}

function remapMovedPaths(pathMap) {
  if (!pathMap.size) return;
  for (const track of library) if (pathMap.has(track.path)) track.path = pathMap.get(track.path);
  PL.replaceMany(pathMap);
  queue = queue.map(path => pathMap.get(path) || path);
  history2 = history2.map(item => ({ ...item, path: pathMap.get(item.path) || item.path }));
  const nextPlays = {};
  for (const [path, value] of Object.entries(plays)) nextPlays[pathMap.get(path) || path] = value;
  plays = nextPlays;
  if (_curPlay?.path && pathMap.has(_curPlay.path)) _curPlay.path = pathMap.get(_curPlay.path);
  const movedSelection = [...selected].map(path => pathMap.get(path) || path);
  selected.clear(); movedSelection.forEach(path => selected.add(path));
  const pins = S().pins || {}; let pinsChanged = false; const nextPins = {};
  for (const [key, paths] of Object.entries(pins)) {
    nextPins[key] = Array.isArray(paths) ? paths.map(path => pathMap.get(path) || path) : paths;
    if (Array.isArray(paths) && nextPins[key].some((path, index) => path !== paths[index])) pinsChanged = true;
  }
  if (pinsChanged) SETTINGS.setSetting("pins", nextPins);
  _localOk.clear(); _localIdx.built = false;
  saveHistory(); savePlays(); savePlayback();
}

function sharedLocalFiles() {
  const references = new Map();
  for (const playlist of PL.getPlaylists()) {
    const unique = new Set(playlist.paths.map(localFileFor).filter(path => path && !isOnline(path)));
    for (const path of unique) references.set(path, (references.get(path) || 0) + 1);
  }
  return [...references].filter(([, count]) => count > 1).map(([path]) => path);
}

async function moveLocalFiles(paths, playlistId = "", destinationOverride = "") {
  const local = [...new Set(paths.map(localFileFor).filter(path => path && !isOnline(path)))];
  if (!local.length) { flash("No local file to move"); return 0; }
  const playlist = PL.getPlaylists().find(item => item.id === playlistId);
  const destination = destinationOverride || await pickMusicDirectory(
    local.length === 1 ? "Move this audio file to…" : `Move ${local.length} audio files to…`,
    playlist?.downloadDir || S().downloadDir || "",
  );
  if (!destination) return 0;
  if (destinationOverride) await invoke("register_roots", { paths: [destination] });
  if (playlist) PL.setDownloadDir(playlist.id, destination);
  const moved = new Map(); const failed = [];
  for (const path of local) {
    try {
      const target = await invoke("move_audio_file", { path, destination });
      if (target && target !== path) moved.set(path, target);
    } catch (error) { failed.push(`${baseName(path)}: ${error}`); }
  }
  remapMovedPaths(moved);
  await Promise.all([saveLibrary({ strict: true }), PL.persist({ strict: true })]);
  renderSources(); renderPlaylists(); refreshView();
  if (failed.length) flash(`Moved ${moved.size}/${local.length} · ${failed[0]}`);
  else flash(`${moved.size || local.length} file${local.length === 1 ? "" : "s"} moved`);
  return moved.size;
}
// Right-click menu for a source folder.
function openSourceCtx(x, y, folder) {
  const menu = $("#ctxMenu");
  menu.innerHTML =
    `<div class="ctx-item" data-a="open">${ic(IC.folder)}Open</div>` +
    `<div class="ctx-item" data-a="reveal">${ic(IC.folder)}Open folder location</div>` +
    `<div class="ctx-item" data-a="refresh">${ic(IC.refresh)}Check for new songs</div>` +
    `<div class="ctx-sep"></div>` +
    `<div class="ctx-item ctx-danger" data-a="remove">${ic(IC.x)}Remove source</div>`;
  placeCtx(menu, x, y);
  menu.querySelectorAll("[data-a]").forEach(it => it.addEventListener("click", () => {
    const a = it.dataset.a;
    closeCtx();
    if (a === "open") openSource(folder);
    else if (a === "reveal") revealPath(folder);
    else if (a === "refresh") rescanFolder(folder);
    else if (a === "remove") removeSource(folder);
  }));
}

// ─── Sources (folders) ───
function closestEl(target, selector) {
  const el = target instanceof Element ? target : target?.parentElement;
  return el ? el.closest(selector) : null;
}
function syncNavSourcesActive() {
  const btn = $("#navSources");
  const d = $("#srcDrop");
  if (!btn) return;
  const open = !!d && !d.hidden;
  btn.setAttribute("aria-expanded", String(open));
  btn.classList.toggle("active", open || active.type === "source");
}
function positionSourcesDrop() {
  const d = $("#srcDrop");
  const wrap = d?.closest(".top-drop-wrap");
  if (!d || d.hidden || !wrap) return;
  if (window.innerWidth <= 700) { d.style.left = ""; d.style.right = ""; return; }
  d.style.left = "0px";
  d.style.right = "auto";
  const r = d.getBoundingClientRect();
  const maxRight = window.innerWidth - 8;
  let shift = 0;
  if (r.right > maxRight) shift = maxRight - r.right;
  if (r.left + shift < 8) shift = 8 - r.left;
  if (shift) d.style.left = `${Math.round(shift)}px`;
}
function openSourcesDrop() {
  const d = $("#srcDrop");
  if (!d) return;
  renderSources();
  d.hidden = false;
  positionSourcesDrop();
  syncNavSourcesActive();
}
function closeSourcesDrop() {
  const d = $("#srcDrop");
  if (!d) return;
  d.hidden = true;
  d.style.left = "";
  d.style.right = "";
  syncNavSourcesActive();
}
function renderSources() {
  const host = $("#sourcesList");
  if (!host) return;
  // Empty sources stay visible: users often register a destination before
  // copying or downloading music into it.
  const shown = folders;
  if (!shown.length) { host.innerHTML = `<div class="src-empty">No folders yet — add one above.</div>`; return; }
  host.innerHTML = shown.map(f => {
    const count = library.filter(t => inFolder(t, f)).length;
    const on = active.type === "source" && samePath(active.id, f);
    return `<div class="src-row ${on ? "active" : ""}" data-src="${esc(f)}" title="${esc(f)}" role="button" tabindex="0">
      <span class="src-ico">${IC.folder}</span>
      <span class="src-name">${esc(baseName(f))}</span>
      <span class="src-count">${count}</span>
      <button type="button" class="src-btn" data-refresh="${esc(f)}" title="Check for new songs">${IC.refresh}</button>
      <button type="button" class="src-btn" data-remove="${esc(f)}" title="Remove source">${IC.x}</button>
    </div>`;
  }).join("");
}

function openSource(folder) {
  if (!folder) return;
  const searchEl = $("#search");
  if (searchEl && searchEl.value) searchEl.value = "";
  active = { type: "source", id: folder };
  closeSourcesDrop();
  markActive();
  selected.clear();
  const tracks = library.filter(t => inFolder(t, folder));
  setViewHead({ icon: IC.folder, title: baseName(folder), subtitle: `${tracks.length} songs · ${folder}` });
  renderTracks(tracks);
}

// Differential refresh: the backend only reads tags of files we don't know yet
// (async command), so refreshing 1000+ known files is near-instant and the UI
// never freezes.
async function diffFolder(folder) {
  // Canonicalize the folder FIRST: rescans can be called with an alias (e.g. a
  // downloadDir that is a symlink twin of a source folder) — without this the
  // prune filter below compares the wrong prefix and freshly scanned files
  // come back under a second spelling.
  if (IS_NATIVE) { try { folder = await invoke("canon_path", { path: folder }); } catch {} }
  // Pass the WHOLE library as "known": if the folder spelling ever drifts from
  // the stored track paths (symlink alias), a folder-scoped set would come back
  // empty and every file would return as "new" — doubling the library.
  const known = library.map(t => t.path);
  const diff = await invoke("scan_diff", { paths: [folder], known }).catch(e => { console.error("[scan]", e); return null; });
  if (!diff) return 0;
  const present = new Set(diff.present || []);
  // `present` is used as PROOF OF DELETION below, so it may only be trusted when
  // the walk actually completed. An unplugged drive, a revoked Android
  // permission or one unreadable subtree used to come back as an empty (or
  // partial) `present` — indistinguishable from "the user deleted everything" —
  // and every track under this source was dropped from the library and saved.
  // Belt & braces: a scan that reports nothing where we had tracks is treated as
  // unreliable too, even if the backend believed it was complete.
  const had = library.reduce((n, t) => n + (inFolder(t, folder) ? 1 : 0), 0);
  if (diff.complete === false || (had && present.size === 0)) {
    console.warn("[scan] unreliable scan of", folder, "— keeping the cached tracks");
    flash(`Could not fully read ${baseName(folder)} — its tracks were kept`);
    return 0;
  }
  const have = new Set(known);
  const fresh = (diff.new_tracks || []).filter(t => !have.has(t.path)); // belt & braces
  // Keep tracks outside this folder + this folder's tracks that still exist, add new.
  library = library.filter(t => !inFolder(t, folder) || present.has(t.path)).concat(fresh);
  applySuppressedFilter(); // the diff may have re-adopted a suppressed track
  return fresh.length;
}
async function rescanFolder(folder) {
  flash(`Checking ${baseName(folder)}…`);
  const fresh = await diffFolder(folder);
  await saveLibrary();
  renderSources();
  const gone = !folders.includes(folder);
  if (!gone && active.type === "source" && active.id === folder) openSource(folder);
  else if (gone || active.type === "library") showLibrary();
  flash(fresh ? `${fresh} new track${fresh === 1 ? "" : "s"} in ${baseName(folder)}` : `No new songs in ${baseName(folder)}`);
}

async function removeSource(folder) {
  if (!await askConfirm("Remove this source?", `${folder}\n\nIts tracks leave the library. The files on disk are NOT deleted.`, "Remove")) return;
  folders = folders.filter(f => f !== folder);
  library = library.filter(t => !inFolder(t, folder));
  saveLibrary();
  renderSources();
  showLibrary();
  flash("Source removed");
}

// ─── Playlists sidebar ───
// Fill a playlist cover element: the custom image if set, else the first track's
// artwork (online thumbnail or embedded local cover) as an auto mosaic-ish tile.
async function plCoverInto(el, pl) {
  if (!el || !pl) return;
  let url = "";
  const mode = playlistCoverMode(pl);
  // Silent on purpose here (this runs for every playlist card on every render —
  // flashing per card would be noise), but the reason must still be inspectable.
  if (mode === "custom" && pl.image) url = await playlistAssetUrl(pl.image);
  if (!url && mode !== "custom" && S().showArt) {
    const candidates = mode === "last" ? [...pl.paths].reverse() : pl.paths;
    for (const p of candidates.slice(0, 15)) {
      const t = trackByPath(p) || onlineIndex.get(p);
      if (t?.thumbnail) { url = t.thumbnail; break; }
      if (t && !isOnline(p)) { try { const c = await invoke("cover", { path: p }); if (c) { url = c; break; } } catch {} }
    }
  }
  if (url) {
    el.style.backgroundImage = `url("${String(url).replace(/"/g, "%22")}")`;
    el.style.setProperty("--playlist-image-opacity", String((Number(pl.imageOpacity) || 100) / 100));
    el.classList.add("has-cover", "playlist-art-opacity"); el.textContent = "";
  }
}

async function hydratePlaylistRowAssets(host, playlists) {
  for (const el of host.querySelectorAll("[data-playlist-asset]")) {
    const pl = playlists.find(item => item.id === el.dataset.playlistAsset);
    const kind = el.dataset.assetKind;
    const path = kind === "follow" ? pl?.followImage : pl?.localImage;
    const url = await playlistAssetUrl(path);
    if (!url || !el.isConnected) continue;
    el.style.backgroundImage = `url("${String(url).replace(/"/g, "%22")}")`;
    el.classList.add("has-custom-asset");
  }
}
function playlistTitles(pl, max = 25) {
  return pl.paths.slice(0, max).map(p => {
    const t = trackByPath(p) || onlineIndex.get(p);
    return (t && t.title) ? t.title : baseName(String(p));
  });
}
function closePreview() { $("#plPreview")?.remove(); }
// Quick peek at a playlist's tracks without opening it (the 👁 button).
function showPlaylistPreview(id, anchor) {
  closePreview();
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  const titles = playlistTitles(pl);
  const box = document.createElement("div");
  box.id = "plPreview"; box.className = "pl-preview";
  box.innerHTML = `<div class="plp-head">${esc(pl.name)} · ${pl.paths.length} track${pl.paths.length === 1 ? "" : "s"}</div>` +
    (titles.length
      ? titles.map((t, i) => `<div class="plp-row"><span class="plp-n">${i + 1}</span> ${esc(t)}</div>`).join("")
      : `<div class="plp-empty">Empty playlist</div>`) +
    (pl.paths.length > titles.length ? `<div class="plp-more">… ${pl.paths.length - titles.length} more</div>` : "");
  document.body.appendChild(box);
  const r = anchor.getBoundingClientRect();
  box.style.left = Math.min(r.right + 8, window.innerWidth - box.offsetWidth - 8) + "px";
  box.style.top = Math.max(8, Math.min(r.top, window.innerHeight - box.offsetHeight - 8)) + "px";
  setTimeout(() => document.addEventListener("click", closePreview, { once: true }), 0);
}
function renderPlaylists() {
  const host = $("#playlistsList");
  const pls = PL.getPlaylists();
  host.innerHTML =
    `<div class="pl-row" id="plNew"><span class="row-ic">${IC.plus}</span> New playlist</div>` +
    pls.map(p => {
      const on = active.type === "playlist" && active.id === p.id;
      const fw = followFor(p.id);
      const localAsset = p.localImage && p.paths.some(path => !!localFileFor(path));
      return `<div class="pl-row ${on ? "active" : ""}" data-pl="${p.id}"><span class="pl-cover" data-cover="${p.id}">${IC.note}</span> <span class="pl-name">${esc(p.name)}${fw ? ` <span class="pl-follow" data-playlist-asset="${p.id}" data-asset-kind="follow" title="Following “${esc(fw.title)}” — new tracks are added automatically">${IC.repeat}</span>` : ""}</span> <span class="pl-count">${p.paths.length}</span>${localAsset ? `<span class="pl-local-asset" data-playlist-asset="${p.id}" data-asset-kind="local" title="Stored locally">${IC.save}</span>` : netSummary(p.paths)}
        <button class="pl-eye" data-eye="${p.id}" title="Preview tracks">${IC.eye}</button>
        <button class="pl-del" data-del="${p.id}" title="Delete">${IC.x}</button></div>`;
    }).join("");
  host.querySelector("#plNew").addEventListener("click", () => { void createPlaylistFlow(); });
  host.querySelectorAll("[data-pl]").forEach(el => {
    el.addEventListener("click", (e) => { if (e.target.dataset.del !== undefined || e.target.dataset.eye !== undefined) return; openPlaylist(el.dataset.pl); });
    el.addEventListener("contextmenu", (e) => { e.preventDefault(); openPlaylistCtx(e.clientX, e.clientY, el.dataset.pl); });
  });
  host.querySelectorAll("[data-eye]").forEach(btn => btn.addEventListener("click", (e) => { e.stopPropagation(); showPlaylistPreview(btn.dataset.eye, btn); }));
  host.querySelectorAll("[data-cover]").forEach(el => { const pl = pls.find(p => p.id === el.dataset.cover); plCoverInto(el, pl); });
  void hydratePlaylistRowAssets(host, pls);
  host.querySelectorAll("[data-del]").forEach(btn => btn.addEventListener("click", async (e) => { e.stopPropagation(); if (await askConfirm("Delete this playlist?", "", "Delete")) { PL.deletePlaylist(btn.dataset.del); renderPlaylists(); } }));
}
function openPlaylist(id) {
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  active = { type: "playlist", id };
  markActive();
  const byPath = new Map(library.map(t => [t.path, t]));
  selected.clear();
  const nDl = downloadablePaths(pl.paths).length;
  const nLocalFiles = new Set(pl.paths.map(localFileFor).filter(path => path && !isOnline(path))).size;
  // Already attempted and permanently gone: reported separately, because a
  // button stuck at "3 mp3" after three failures reads as the app doing
  // nothing.
  // Only tracks the source refuses outright are hidden — the ones that cannot
  // be downloaded AND cannot be streamed, so they would only ever be a dead row
  // that fails on every play. An earlier revision hid every track without a
  // local file, which emptied a playlist the moment it was imported without
  // "Save locally": those tracks stream perfectly well and must stay visible.
  // Nothing is removed either — pl.paths is untouched and the subtitle states
  // the count, rather than letting songs seem to vanish.
  const shownPaths = pl.paths.filter(p => !(isStreamTrack(p) && dlBlock[ytId(p)]));
  const nHidden = pl.paths.length - shownPaths.length;
  const fw = followFor(id);
  const playlistActions = buildLibraryActions({ downloadableCount: nDl, scope: "playlist" });
  setViewHead({
    icon: IC.note, title: pl.name, subtitle: `${shownPaths.length} songs${nHidden ? ` · ${nHidden} unavailable (hidden)` : ""}${fw ? ` · ↻ followed` : ""}`,
    // The library's five actions, acting on this playlist. Appearance, follow,
    // folder and file moves stay in the playlist's right-click menu.
    actions: renderLibraryActions(playlistActions, icon => ic(IC[icon]), esc),
  });
  bindLibraryActions($, playlistActions, {
    refresh: refreshActiveViewAction,
    addUrl: () => addUrlToPlaylist(id),
    download: () => downloadPlaylist(id),
    cleanDuplicates: () => checkDuplicatesFlow("playlist", id),
    deleteBlocked: () => deleteBlockedTracks(PL.getPlaylists().find(p => p.id === id)?.paths || []),
  }, runCleanup);
  const vhIcon = $("#viewHead .vh-icon"); if (vhIcon) { vhIcon.classList.add("vh-cover"); plCoverInto(vhIcon, pl); }
  applyPlaylistBanner(pl).then(() => applyIconOnly()).catch(() => {});
  renderTracks(shownPaths.map(p => {
    const local = localFileFor(p);
    if (local) return byPath.get(local) || library.find(t => t.path === local) || ensureOnlineTrack(p);
    return byPath.get(p) || ensureOnlineTrack(p);
  }).filter(Boolean));
}

async function addUrlToPlaylist(id) {
  if (!IS_NATIVE) { flash("Adding by URL needs the native app"); return; }
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  const url = await askText(`Add a video to “${pl.name}”`, { placeholder: "YouTube video URL", ok: "Add video" });
  if (!url) return;
  flash("Fetching…");
  try {
    const { added, where } = await addSongFromUrl(url, id, !!S().autoSaveImports);
    flash(added ? `Added to ${where}` : `Already in ${where}`);
  } catch (e) { flash(`Could not add: ${e}`); }
}

// Import → Song: one YouTube video, into the library alone or into a chosen
// playlist. Playlist URLs belong to Import → Playlist, where follow/download
// intent is explicit.
async function addSongFromUrl(url, target, saveLocally) {
  const res = await invoke("yt_playlist", { url: normalizeSingleVideoUrl(url) });
  const t = onlineFromResult(singleTrackFromResult(res));
  onlineIndex.set(t.path, t);
  // Same song = same video id: a playlist or library holding the saved
  // "… [id].mp3" already has it, and comparing raw paths added a streamed
  // duplicate next to the local file.
  const vid = ytId(t.path);
  const same = path => path === t.path || videoIdOf(path) === vid;
  const local = libraryLocalFor(vid);
  let added, where;
  if (target) {
    const pl = PL.getPlaylists().find(p => p.id === target);
    if (!pl) throw new Error("that playlist no longer exists");
    added = !pl.paths.some(same);
    if (added) PL.addToPlaylist(target, local || t.path);
    where = `“${pl.name}”`;
  } else {
    added = !local && !library.some(item => same(item.path));
    // Explicitly brought back: lift an earlier "deleted, never re-add" memory
    // (unsuppress also puts the track back in the library).
    if (suppressedSet.has(vid)) await unsuppress(vid);
    if (added && !library.some(item => same(item.path))) library = library.concat(t);
    where = "your library";
  }
  if (adoptPlaylistOnline() || !target) await saveLibrary();
  await saveOnline();
  if (added && S().autoLyrics) queueLyricsLookup(t, t.path);
  renderPlaylists();
  if (active.type === "playlist" && active.id === target) openPlaylist(target);
  else if (active.type === "library") refreshView();
  // Only a track that still needs a file: already local or known unavailable
  // ones are left alone.
  if (saveLocally) { const todo = downloadablePaths([t.path]); if (todo.length) downloadTracks(todo); }
  return { track: t, added, where };
}

function setImportKind(kind) {
  document.querySelectorAll(".pick-kind-btn").forEach(btn => {
    const on = btn.dataset.kind === kind;
    btn.classList.toggle("on", on); btn.setAttribute("aria-selected", String(on));
  });
  $("#pickSong").hidden = kind !== "song";
  $("#pickPlaylist").hidden = kind !== "playlist";
  if (kind === "song") setTimeout(() => $("#songUrl")?.focus(), 0);
}
// The open playlist is preselected: importing from inside a playlist means "here".
function fillSongTargets(selectedId = active.type === "playlist" ? active.id : "") {
  $("#songTarget").innerHTML =
    `<option value="">Library only</option>` +
    PL.getPlaylists().map(p => `<option value="${esc(p.id)}" ${p.id === selectedId ? "selected" : ""}>${esc(p.name)}</option>`).join("") +
    `<option value="__new">New playlist…</option>`;
}
function songStatus(text, error = false) {
  const el = $("#songStatus");
  el.textContent = text; el.classList.toggle("set-error", error);
}
async function submitSong() {
  if (!IS_NATIVE) { songStatus("Adding a song needs the Windows app", true); return; }
  const url = $("#songUrl").value.trim();
  if (!url) { songStatus("Paste a YouTube video link first.", true); return; }
  let target = $("#songTarget").value;
  if (target === "__new") {
    const pl = await createPlaylistFlow();
    if (!pl) { fillSongTargets(); return; }
    target = pl.id; fillSongTargets(target);
  }
  const go = $("#songGo");
  go.disabled = true; songStatus("Fetching…");
  try {
    const result = await addSongFromUrl(url, target, $("#songSave").checked);
    songStatus(result.added ? `Added “${result.track.title}” to ${result.where}.` : `Already in ${result.where}.`);
    flash(result.added ? `Added to ${result.where}` : `Already in ${result.where}`);
    $("#songUrl").value = "";
  } catch (e) {
    songStatus(`Could not add: ${String(e).slice(0, 140)}`, true);
  } finally { go.disabled = false; }
}

// Offers to save what was just added. Never automatic: an import of 200 tracks
// would fire that many downloads nobody asked for, and the storage cap is
// reached fast.
async function offerDownloadNew(paths, where) {
  const todo = downloadablePaths(paths);
  if (!todo.length) return;
  const ok = await askConfirm(
    `Save ${todo.length} new track${todo.length === 1 ? "" : "s"} locally?`,
    `${todo.length === 1 ? "It will be saved" : "They will be saved"} as mp3 and ${todo.length === 1 ? "plays" : "play"} offline. Otherwise ${todo.length === 1 ? "it keeps streaming" : "they keep streaming"}.`,
    "Download"
  );
  if (ok) downloadTracks(todo);
}

// Follow an ALREADY-imported playlist: reuse its remembered source URL, or ask
// for one. Everything currently upstream or already in the playlist counts as
// known — only future additions will arrive.
async function followPlaylistFlow(id) {
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  let url = pl.sourceUrl || await askText("Follow a playlist", { placeholder: "YouTube playlist URL", ok: "Follow" });
  if (!url || !url.trim()) return;
  url = url.trim();
  flash("Linking playlist…");
  try {
    const res = await invoke("yt_playlist", { url });
    const upstream = (res.tracks || []).map(t => t.id);
    const local = pl.paths
      .map(p => (isOnline(p) ? ytId(p) : (String(p).match(/\[([A-Za-z0-9_-]{11})\]/) || [])[1]))
      .filter(Boolean);
    addFollow({ url, title: res.title || pl.name, playlistId: id, autoDownload: S().autoDownloadFollows || S().autoSaveImports, knownIds: [...upstream, ...local] });
    PL.setSourceUrl(id, url);
    renderPlaylists(); openPlaylist(id);
    flash(`Following “${res.title || pl.name}” — new tracks will be added automatically`);
  } catch (e) { flash(`Cannot follow: ${e}`); }
}
async function unfollowPlaylist(id) {
  const fw = followFor(id);
  if (!fw) return;
  if (!await askConfirm(`Unfollow “${fw.title}”?`, "Already-added tracks are kept.", "Unfollow")) return;
  follows = follows.filter(f => f.id !== fw.id);
  saveFollows(); renderPlaylists(); openPlaylist(id);
  flash("Unfollowed");
}

// ─── Import a playlist from another app ───
// A local/YouTube player can't read Spotify audio, but it can take a playlist's
// song list (title + artist) — from a public Spotify link (backend scrape) or a
// pasted "Artist - Title" list — match each track on YouTube, and collect them
// into a new local playlist (optionally downloaded to mp3).
function openImportPick(kind = "song") {
  toggleSidebar(false);
  fillSongTargets();
  $("#songUrl").value = ""; songStatus("");
  $("#songSave").checked = !!S().autoSaveImports;
  $("#pickModal").hidden = false;
  setImportKind(kind);
}
let _extBusy = false, _extCancel = false;
function openExtImport() {
  if (!IS_NATIVE) { flash("Importing needs the native app"); return; }
  _extBusy = false; _extCancel = false;
  $("#extInput").value = ""; $("#extName").value = ""; $("#extDl").checked = S().autoSaveImports;
  extStatus(""); $("#extBar").hidden = true; $("#extBarFill").style.width = "0%";
  $("#extCancel").hidden = true; $("#extGo").disabled = false;
  $("#extModal").hidden = false; $("#extInput").focus();
}

async function importJsonMusicList(raw, path) {
    const { tracks, invalid, duplicates } = parseMusicList(raw);
    const name = baseName(path).replace(/\.json$/i, "").trim() || "Imported music list";
    let playlist = PL.getPlaylists().find(item => item.name.toLowerCase() === name.toLowerCase());
    if (!playlist) playlist = PL.createPlaylist(name);

    const missing = [];
    let existing = 0, unavailable = 0;
    for (const track of tracks) {
      const current = onlineIndex.get(track.path);
      onlineIndex.set(track.path, current ? { ...track, ...current } : track);
      const local = libraryLocalFor(ytId(track.path));
      if (local) existing++;
      else if (dlBlock[ytId(track.path)]) unavailable++;
      else missing.push(track.path);
    }
    playlist.paths = mergeMusicListPaths(playlist.paths, tracks, libraryLocalFor);
    await Promise.all([PL.persist({ strict: true }), saveOnline({ strict: true })]);
    renderPlaylists(); openPlaylist(playlist.id);

    const skipped = invalid + duplicates;
    backupStatus(`Imported ${tracks.length} tracks into “${name}”${skipped ? ` · ${skipped} skipped` : ""}.`);
    flash(`Imported ${tracks.length} tracks into “${name}”${skipped ? ` · ${skipped} skipped` : ""}`);
    if (!missing.length) {
      flash(unavailable
        ? `Music list imported · ${existing} local · ${unavailable} unavailable skipped`
        : "Music list imported · every title is already downloaded");
      return;
    }
    const confirmed = await askConfirm(
      `Download ${missing.length} missing title${missing.length === 1 ? "" : "s"}?`,
      `${existing} already exist locally${unavailable ? ` · ${unavailable} unavailable skipped` : ""}. Only missing YouTube IDs will be queued as mp3.`,
      "Download missing", "Not now",
    );
    if (confirmed) {
      const downloadDir = await choosePlaylistDirectory(playlist.id, `Choose where “${playlist.name}” stores mp3 files`);
      if (downloadDir) downloadTracks(missing, true, downloadDir);
    }
}
function extStatus(msg, err) { const el = $("#extStatus"); el.textContent = msg; el.style.color = err ? "#f59e0b" : ""; }
function extDone() { _extBusy = false; $("#extGo").disabled = false; $("#extCancel").hidden = true; }
async function runExtImport() {
  if (_extBusy) return;
  const raw = $("#extInput").value.trim();
  if (!raw) { extStatus("Paste a Spotify link or a song list first.", true); return; }
  _extBusy = true; _extCancel = false;
  const name0 = $("#extName").value.trim();
  const dl = $("#extDl").checked;
  let downloadDir = "";
  if (dl) {
    downloadDir = await pickMusicDirectory(`Choose where “${name0 || "Imported playlist"}” stores mp3 files`, S().downloadDir || "");
    if (!downloadDir) { extDone(); return; }
  }
  const sp = raw.match(/(?:https?:\/\/[^\s]*open\.spotify\.com\/[^\s]+|spotify:(?:playlist|album|track):[A-Za-z0-9]+)/);
  // Everything below runs in the background (Activity drawer): close the modal
  // right away so the user can keep using the app while tracks are matched.
  $("#extModal").hidden = true;
  flash("Import running in the background — watch the Activity badge");
  const tid = taskStart("Playlist import", { detail: sp ? "reading Spotify…" : "reading list…", pct: 0, cancel: () => { _extCancel = true; } });

  let name = name0;
  let jobs = []; // { q, dur } — dur (secs) picks the best YouTube hit when known
  try {
    if (sp) {
      const imp = await invoke("import_spotify", {
        url: sp[0],
        clientId: S().spotifyClientId || "",
        clientSecret: S().spotifyClientSecret || "",
      });
      if (!name) name = imp.name;
      jobs = (imp.tracks || [])
        .map(t => ({ q: `${t.artist} ${t.title}`.trim(), dur: Number(t.duration_secs) || 0 }))
        .filter(j => j.q);
    } else {
      // Pasted list: one song per line (drop stray URLs / blank lines).
      jobs = raw.split(/\r?\n/).map(l => l.trim()).filter(l => l && !/^https?:\/\//.test(l)).map(q => ({ q, dur: 0 }));
    }
  } catch (e) { taskEnd(tid, { status: "error", detail: String(e) }); extDone(); return; }
  if (!jobs.length) { taskEnd(tid, { status: "error", detail: "nothing to import" }); extDone(); return; }

  const resolved = [], missed = [];
  for (let i = 0; i < jobs.length; i++) {
    if (_extCancel) break;
    const { q, dur } = jobs[i];
    taskUpdate(tid, { detail: `${i + 1}/${jobs.length} — ${q}`, pct: (i / jobs.length) * 100 });
    try {
      // Take the top few hits and prefer the one whose duration matches the
      // Spotify track — kills most "live version / sped up / 10h loop" misses.
      const res = await invoke("yt_search", { query: q, limit: dur ? 3 : 1, offset: 0 });
      const hits = Array.isArray(res) ? res : [];
      let hit = hits[0];
      if (dur && hits.length > 1) {
        const scored = hits.map(h => ({ h, d: Math.abs((Number(h.duration_secs) || 0) - dur) }));
        scored.sort((a, b) => a.d - b.d);
        if (scored[0].d <= 15) hit = scored[0].h; // close-enough duration wins
      }
      if (hit) resolved.push(onlineFromResult(hit)); else missed.push(q);
    } catch { missed.push(q); }
  }
  if (!resolved.length) { taskEnd(tid, { status: "error", detail: "no track matched on YouTube" }); extDone(); return; }

  resolved.forEach(t => onlineIndex.set(t.path, t));
  const pl = PL.createPlaylist(name || "Imported playlist", downloadDir);
  resolved.forEach(t => PL.addToPlaylist(pl.id, t.path));
  saveOnline(); renderPlaylists();
  if (dl) downloadTracks(resolved.map(t => t.path), false, downloadDir);
  extDone();
  taskEnd(tid, {
    detail: `${resolved.length} imported${missed.length ? ` · ${missed.length} not found` : ""}${_extCancel ? " (stopped)" : ""} — click to open`,
    onClick: () => openPlaylist(pl.id),
  });
  flash(`Imported ${resolved.length} track${resolved.length === 1 ? "" : "s"}${missed.length ? ` · ${missed.length} not found` : ""}${_extCancel ? " (stopped)" : ""}${dl ? " · downloading…" : ""}`);
}

// ─── YouTube search (Enter in the search bar) ───
let onlineResults = [];   // video results
let onlinePlaylists = []; // playlist results (shown when the Playlists filter is on)
let onlineQuery = "";
let ytPage = 0, ytHasMore = false;
// Artist/channel header card shown on the first page of a search.
let ytArtist = null, ytArtistMode = "videos", ytArtistPls = [];
// Phones default to the row list (readable 2-line titles, 40px covers — the
// box recipe that renders everywhere); desktop keeps the card grid. Separate
// keys so each device class remembers its own explicit toggle.
function ytViewMode() { return IS_TOUCH ? (S().ytViewTouch || "list") : (S().ytView || "grid"); }
function renderOnlineResults() {
  active = { type: "online", id: onlineQuery };
  markActive();
  const plMode = !!ytArtist && ytArtistMode === "playlists" && ytPage === 0;
  const wantVideos = S().ytIncludeVideos !== false;
  const wantPlaylists = S().ytIncludePlaylists !== false;
  const shown = plMode ? [] : (wantVideos ? onlineResults : []);
  // Tracks already saved locally sink to their own section at the bottom.
  const fresh = [], owned = [];
  if (!plMode) for (const t of shown) (libraryLocalFor(ytId(t.path)) ? owned : fresh).push(t);
  const pls = plMode ? [] : (wantPlaylists ? onlinePlaylists : []);
  setViewHead({
    icon: IC.globe, title: "YouTube",
    subtitle: plMode
      ? `Playlists of ${ytArtist.title} · ${ytArtistPls.length}`
      : `Page ${ytPage + 1} · ${shown.length} video${shown.length === 1 ? "" : "s"}` +
        (pls.length ? ` · ${pls.length} playlist${pls.length === 1 ? "" : "s"}` : "") +
        ` for “${onlineQuery}”` +
        (owned.length ? ` · ${owned.length} already in your library` : ""),
    actions: plMode ? "" :
      `<div class="yt-viewtog">
        <button id="ytGridBtn" class="btn-line sm ${ytViewMode() === "grid" ? "ac-on" : ""}" title="Card view (mini YouTube)">${IC.grid}</button>
        <button id="ytListBtn" class="btn-line sm ${ytViewMode() === "list" ? "ac-on" : ""}" title="List view">${IC.rows}</button>
      </div>` +
      `<label class="yt-inc"><input type="checkbox" id="ytIncVid" ${wantVideos ? "checked" : ""}> Videos</label>` +
      `<label class="yt-inc"><input type="checkbox" id="ytIncPl" ${wantPlaylists ? "checked" : ""}> Playlists</label>` +
      `<button id="ytPrev" class="btn-line sm" ${ytPage ? "" : "disabled"}>${IC.arrowL} Prev</button>` +
      `<button id="ytNext" class="btn-line sm" ${ytHasMore ? "" : "disabled"}>Next ${IC.arrowR}</button>`,
  });
  $("#ytIncVid")?.addEventListener("change", e => {
    SETTINGS.setSetting("ytIncludeVideos", e.target.checked);
    // Fetch videos lazily if they were toggled on and we never got them.
    if (e.target.checked && !onlineResults.length) searchOnline(onlineQuery, ytPage);
    else renderOnlineResults();
  });
  $("#ytIncPl")?.addEventListener("change", e => {
    SETTINGS.setSetting("ytIncludePlaylists", e.target.checked);
    if (e.target.checked && !onlinePlaylists.length) searchOnline(onlineQuery, ytPage);
    else renderOnlineResults();
  });
  const ytPageNow = ytPage;
  $("#ytPrev")?.addEventListener("click", () => searchOnline(onlineQuery, ytPageNow - 1));
  $("#ytNext")?.addEventListener("click", () => searchOnline(onlineQuery, ytPageNow + 1));
  $("#ytGridBtn")?.addEventListener("click", () => { SETTINGS.setSetting(IS_TOUCH ? "ytViewTouch" : "ytView", "grid"); renderOnlineResults(); });
  $("#ytListBtn")?.addEventListener("click", () => { SETTINGS.setSetting(IS_TOUCH ? "ytViewTouch" : "ytView", "list"); renderOnlineResults(); });
  if (plMode) {
    renderArtistPlaylists();
  } else if (ytViewMode() === "grid") {
    renderYtGrid(sortTracks([...fresh]), sortTracks([...owned]), pls);
  } else {
    renderTracks([...sortTracks([...fresh]), ...sortTracks([...owned])], true);
    if (owned.length) {
      const host = $("#trackList");
      const firstOwned = host.querySelector(`.track[data-idx="${fresh.length}"]`);
      if (firstOwned) firstOwned.insertAdjacentHTML("beforebegin", `<div class="list-sep">${IC.check} Already in your library</div>`);
      for (let i = fresh.length; i < view.length; i++) host.querySelector(`.track[data-idx="${i}"]`)?.classList.add("owned");
    }
    if (pls.length) prependPlaylistList(pls); // list view: playlists as rows on top
    // The "# TITLE ALBUM ⏱" columns belong to the local library table — they
    // don't line up with (or apply to) YouTube results and playlist cards.
    showListChrome(false);
  }
  injectArtistCard();
}
// A row of playlist cards (thumbnail + title + author + count) shown above the
// video results; clicking one opens the playlist detail window.
function playlistCardHtml(p, i) {
  const cnt = p.count ? `${p.count} track${p.count === 1 ? "" : "s"}` : "playlist";
  return `<div class="pl-card" data-plhit="${i}" title="${esc(p.title)}">
    <div class="pc-thumb"${p.thumbnail ? ` style="background-image:url('${esc(p.thumbnail)}')"` : ""}><span class="pc-badge">${IC.list}</span></div>
    <div class="pc-meta"><div class="pc-title">${esc(p.title)}</div><div class="pc-sub">${esc(p.author || "YouTube")} · ${cnt}</div></div>
  </div>`;
}
function wirePlaylistCards(root, pls) {
  root.querySelectorAll("[data-plhit]").forEach(el => {
    el.addEventListener("click", () => openPlaylistDetail(pls[Number(el.dataset.plhit)]));
    // Playlist cards had no right-click at all: every other result in this view
    // answers to one, so landing on a card felt like the menu had broken.
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      openPlaylistHitCtx(e.clientX, e.clientY, pls[Number(el.dataset.plhit)]);
    });
  });
}

// Right-click menu for a playlist found in search results — it is not in the
// library yet, so the actions are about bringing it in, not editing it.
function openPlaylistHitCtx(x, y, p) {
  if (!p) return;
  const menu = $("#ctxMenu");
  menu.innerHTML =
    `<div class="ctx-item" data-a="open">${ic(IC.eye)}Preview tracks</div>` +
    `<div class="ctx-item" data-a="import">${ic(IC.dl)}Import playlist</div>` +
    `<div class="ctx-item" data-a="url">${ic(IC.link)}Copy source link</div>`;
  placeCtx(menu, x, y);
  menu.querySelectorAll("[data-a]").forEach(it => it.addEventListener("click", async () => {
    const a = it.dataset.a;
    closeCtx();
    if (a === "open") openPlaylistDetail(p);
    else if (a === "import") importChannelPlaylist(p.url);
    else if (a === "url") { try { await navigator.clipboard.writeText(p.url); flash("Link copied"); } catch { flash("Could not copy the link"); } }
  }));
}
function prependPlaylistList(pls) {
  const host = $("#trackList");
  const wrap = document.createElement("div");
  wrap.className = "pl-card-row";
  wrap.innerHTML = `<div class="list-sep">${IC.list} Playlists (${pls.length})</div>` + pls.map(playlistCardHtml).join("")
    + (view.length ? `<div class="list-sep">${IC.music} Songs (${view.length})</div>` : "");
  host.insertAdjacentElement("afterbegin", wrap);
  wirePlaylistCards(wrap, pls);
  proxyCovers(wrap);
}
// WebKitGTK (desktop) and some WebViews pass @supports(aspect-ratio) yet lay
// out stretch-sized flex children at 0 height → video covers (and the duration
// badge inside them) silently vanish while the playlists' fixed-size boxes
// keep painting. Pin every thumb to a measured pixel height instead — the
// fixed-size box is the one recipe that renders on every engine we've met.
function fixThumbHeights(root) {
  // Read every width FIRST, then write every height. Interleaving them made each
  // write invalidate layout for the next read — one forced synchronous reflow
  // per card (~50 of them on a YouTube grid page).
  const els = [...(root || document).querySelectorAll(".yc-thumb")];
  const widths = els.map(el => el.clientWidth);
  for (let i = 0; i < els.length; i++) {
    if (widths[i]) els[i].style.height = Math.round(widths[i] * 9 / 16) + "px";
  }
}
// Wheel movement stays browser-native. Do not add an rAF scrollTop interpolator
// here: it makes trackpad and scrollbar input fight a stale animation target.
let _thumbRz = 0;
window.addEventListener("resize", () => {
  clearTimeout(_thumbRz);
  _thumbRz = setTimeout(() => {
    const host = $("#trackList");
    if (host && host.classList.contains("yt-grid")) fixThumbHeights(host);
  }, 120);
});
// Mini-YouTube card grid: 16:9 thumbnail + duration badge + channel + views,
// hover ▶ plays instantly. Cards keep the .track class + data-path/data-idx so
// the existing delegation (select, double-click, context menu) works untouched.
let _gridSeq = 0;
async function renderYtGrid(fresh, owned, playlists = []) {
  view = [...fresh, ...owned];
  updateCount();
  const host = $("#trackList");
  showListChrome(false);
  host.classList.add("yt-grid");
  if (!view.length && !playlists.length) { host.innerHTML = `<div class="empty"><div class="empty-ico">${IC.music}</div>No results.</div>`; return; }
  // The results should appear COMPLETE: preload every cover into the proxy
  // cache behind a percent bar, then inject the finished grid in one go.
  const seq = ++_gridSeq;
  const urls = IS_NATIVE ? [...new Set([...playlists.map(p => p.thumbnail), ...view.map(t => t.thumbnail)].filter(Boolean))] : [];
  if (urls.length) {
    let done = 0;
    host.innerHTML = `<div class="yt-loading"><div class="yt-prog"><div class="yt-prog-fill" id="ytProgFill"></div></div><div class="yt-prog-txt" id="ytProgTxt">Loading covers… 0%</div></div>`;
    await Promise.all(urls.map(u => netThumb(u).catch(() => {}).then(() => {
      done++;
      if (seq !== _gridSeq) return;
      const pct = Math.round(done / urls.length * 100);
      const f = $("#ytProgFill"), t = $("#ytProgTxt");
      if (f) f.style.width = pct + "%";
      if (t) t.textContent = `Loading covers… ${pct}%`;
    })));
    if (seq !== _gridSeq) return; // a newer search/render took over meanwhile
  }
  const nowPath = curIndex >= 0 ? queue[curIndex] : null;
  const card = (t, i, own) => {
    const vs = fmtViews(t.views);
    return `<div class="track yt-card ${nowPath === t.path ? "playing" : ""} ${own ? "owned" : ""} ${selected.has(t.path) ? "selected" : ""}" data-path="${esc(t.path)}" data-idx="${i}">
      <div class="yc-thumb"${t.thumbnail ? ` style="background-image:url('${esc(t.thumbnail)}')"` : ""}>
        <span class="yc-dur">${fmtDur(t.duration_secs)}</span>
        ${own ? `<span class="yc-own" title="Already in your library">${IC.check}</span>` : ""}
        <button class="yc-play" data-play="${i}" title="Play now">${IC.play}</button>
      </div>
      <div class="yc-meta">
        <div class="yc-title" title="${esc(t.title)}">${esc(t.title)}</div>
        <div class="yc-sub">${esc(t.artist)}${vs ? ` · ${vs}` : ""}</div>
      </div>
      <button class="more yc-more" title="More" data-more="${i}">${IC.dots}</button>
    </div>`;
  };
  const plHtml = playlists.length
    ? `<div class="list-sep">${IC.list} Playlists (${playlists.length})</div>` + `<div class="pl-card-grid">` + playlists.map(playlistCardHtml).join("") + `</div>`
    : "";
  // An explicit "Songs" header whenever both kinds are on screen — without it
  // the playlist cards and the video cards read as one continuous blob.
  const songSep = playlists.length && (fresh.length || owned.length)
    ? `<div class="list-sep">${IC.music} Songs (${fresh.length + owned.length})</div>`
    : "";
  host.innerHTML =
    plHtml + songSep +
    fresh.map((t, i) => card(t, i, false)).join("") +
    (owned.length
      ? `<div class="list-sep">${IC.check} Already in your library</div>` + owned.map((t, i) => card(t, fresh.length + i, true)).join("")
      : "");
  if (playlists.length) wirePlaylistCards(host, playlists);
  updatePlayingRow();
  proxyCovers(host);
  fixThumbHeights(host);
}
// The channel header (avatar, name, mode toggle, "Download all"), pinned above
// the results on page 1 once yt_channel resolves.
function injectArtistCard() {
  if (!ytArtist || ytPage !== 0) return;
  const a = ytArtist;
  const card = document.createElement("div");
  card.className = "artist-card";
  card.innerHTML =
    `<div class="ac-avatar"${a.thumbnail ? ` style="background-image:url('${esc(a.thumbnail)}')"` : ""}></div>
     <div class="ac-meta"><div class="ac-name">${esc(a.title)}</div><div class="ac-sub">YouTube channel</div></div>
     <div class="ac-actions">
       <button class="btn-line sm ${ytArtistMode === "videos" ? "ac-on" : ""}" data-ac="videos">${ic(IC.play)}Videos</button>
       <button class="btn-line sm ${ytArtistMode === "playlists" ? "ac-on" : ""}" data-ac="playlists">${ic(IC.list)}Playlists</button>
       <button class="btn-line sm" data-ac="dl">${ic(IC.upload)}Download all</button>
     </div>`;
  $("#trackList").insertAdjacentElement("afterbegin", card);
  card.querySelector('[data-ac="videos"]').addEventListener("click", () => { if (ytArtistMode !== "videos") { ytArtistMode = "videos"; renderOnlineResults(); } });
  card.querySelector('[data-ac="playlists"]').addEventListener("click", loadArtistPlaylists);
  card.querySelector('[data-ac="dl"]').addEventListener("click", downloadArtistAll);
  proxyCovers(card);
}
function renderArtistPlaylists() {
  const host = $("#trackList");
  host.classList.remove("yt-grid");
  showListChrome(false);
  host.innerHTML = ytArtistPls.length
    ? ytArtistPls.map((p, i) => `<div class="ac-pl" data-acpl="${i}" title="${esc(p.url)}"><span class="ac-pl-t">${esc(p.title)}</span><span class="ac-pl-a">${esc(p.author || "")}</span></div>`).join("")
    : `<div class="empty"><div class="empty-ico">${IC.music}</div>No public playlists on this channel.</div>`;
  host.querySelectorAll("[data-acpl]").forEach(el => el.addEventListener("click", () => importChannelPlaylist(ytArtistPls[Number(el.dataset.acpl)].url)));
}
async function loadArtistPlaylists() {
  if (!ytArtist) return;
  ytArtistMode = "playlists";
  const host = $("#trackList");
  host.innerHTML = `<div class="empty"><div class="empty-ico">${IC.radio}</div>Loading playlists…</div>`;
  injectArtistCard();
  try {
    ytArtistPls = await invoke("yt_channel_playlists", { url: ytArtist.url, limit: 40, offset: 0 });
    renderOnlineResults();
  } catch (e) {
    host.innerHTML = `<div class="empty"><div class="empty-ico">${IC.alert}</div>${esc(String(e))}</div>`;
    injectArtistCard();
  }
}
// Preview/import one of the channel's playlists via the existing import modal.
function importChannelPlaylist(url) {
  openImport();
  $("#impUrl").value = url;
  impFetch();
}
async function downloadArtistAll() {
  // Pinned once: listing a big channel takes minutes, and any search started
  // meanwhile reassigns `ytArtist`. Reading the global after the await named the
  // WRONG artist in the confirm dialog (while queueing the right one), or threw
  // on `.title` once a new search had reset it to null.
  const art = ytArtist;
  if (!art) return;
  const tid = taskStart(`Listing ${art.title}`, { detail: "fetching the full track list…" });
  let all;
  try { all = await invoke("yt_channel_all", { url: art.url }); }
  catch (e) { taskEnd(tid, { status: "error", detail: String(e) }); flash(`Could not list tracks: ${e}`); return; }
  if (!all?.length) { taskEnd(tid, { status: "error", detail: "no videos found" }); flash("No videos found on this channel"); return; }
  taskEnd(tid, { detail: `${all.length} tracks listed`, ttl: 4000 });
  if (!await askConfirm(`Download everything from ${art.title}?`, `${all.length} track${all.length === 1 ? "" : "s"} will be queued as mp3 (already-downloaded ones are skipped).`, `Download ${all.length}`)) return;
  const tracks = all.map(onlineFromResult);
  tracks.forEach(t => onlineIndex.set(t.path, t));
  saveOnline();
  downloadTracks(tracks.map(t => t.path));
}
let _searchSeq = 0;
// Separate counter for background searches (Ctrl+Enter). Without it, starting a
// background search would cancel the displayed one and vice versa — while the
// whole point is to run them in parallel.
let _bgSearchSeq = 0;
// bg = background search (Ctrl+Enter): it does NOT take over the view. The
// result parks in the Activity drawer, clickable whenever you want it — several
// searches can therefore ripen in parallel while you keep listening.

async function searchOnline(q, page = 0, bg = false) {
  if (!q) return;
  if (!IS_NATIVE) { flash("YouTube search needs the native app"); return; }
  const seq = bg ? ++_bgSearchSeq : ++_searchSeq;
  const stale = () => (bg ? seq !== _bgSearchSeq : seq !== _searchSeq);
  ytPage = Math.max(0, page);
  if (!bg) {
    onlineQuery = q;
    if (ytPage === 0) { ytArtist = null; ytArtistMode = "videos"; ytArtistPls = []; }
    active = { type: "online", id: q };
    markActive();
    selected.clear();
    setViewHead({ icon: IC.globe, title: "YouTube", subtitle: `Searching “${q}” — page ${ytPage + 1}… (you can keep browsing)` });
    showListChrome(false);
    $("#trackList").classList.remove("yt-grid");
    $("#trackList").innerHTML = `<div class="empty"><div class="empty-ico">${IC.radio}</div>Searching YouTube… Feel free to browse — the result lands in the Activity badge.</div>`;
  }
  const tid = taskStart(`Search “${q}”`, { detail: bg ? "in the background" : `page ${ytPage + 1}` });
  try {
    const limit = Number(S().searchLimit) || 20;
    const wantVideos = S().ytIncludeVideos !== false;
    const wantPlaylists = S().ytIncludePlaylists !== false;
    // Fire both in parallel but DON'T let the (slower, natively-scraped)
    // playlist lookup hold back the video results — render the videos the moment
    // they land, then slot the playlists in when they arrive. Waiting on both
    // was what made search feel "way too long".
    const plP = wantPlaylists
      ? invoke("yt_search_playlists", { query: q, limit: Math.min(12, limit), offset: ytPage * Math.min(12, limit) }).catch(() => [])
      : Promise.resolve([]);
    const res = wantVideos ? await invoke("yt_search", { query: q, limit, offset: ytPage * limit }) : [];
    if (stale()) { taskDrop(tid); return; } // superseded by a newer search
    ytHasMore = Array.isArray(res) && res.length >= limit;
    onlineResults = (res || []).map(onlineFromResult);
    onlinePlaylists = []; // filled in below when plP resolves
    onlineResults.forEach(t => onlineIndex.set(t.path, t));
    // Don't clobber wherever the user navigated meanwhile: render only if the
    // online view is still current, otherwise park the result in Activity.
    if (active.type === "online" && active.id === q) {
      renderOnlineResults();
      taskEnd(tid, { detail: `${onlineResults.length} results`, ttl: 5000 });
    } else {
      // Results are CAPTURED in the closure, not reread from the global: two
      // searches parked at once used to overwrite each other, and clicking the
      // older one showed the newer one's results. Ctrl+Enter makes exactly that
      // situation common.
      const mine = onlineResults.slice();
      const minePage = ytPage;
      taskEnd(tid, {
        detail: `${mine.length} results — click to view`,
        onClick: () => {
          onlineQuery = q; ytPage = minePage; onlineResults = mine;
          onlinePlaylists = []; ytArtist = null; ytArtistMode = "videos"; ytArtistPls = [];
          active = { type: "online", id: q };
          markActive();
          renderOnlineResults();
        },
      });
      flash(`Search “${q}” ready — see the Activity badge`);
    }
    // Playlists arrive independently → merge them in without blocking the videos.
    plP.then(pls => {
      if (stale()) return;
      onlinePlaylists = Array.isArray(pls) ? pls : [];
      if (onlinePlaylists.length && active.type === "online" && onlineQuery === q) renderOnlineResults();
    });
  } catch (e) {
    if (stale()) { taskDrop(tid); return; }
    taskEnd(tid, { status: "error", detail: String(e) });
    if (active.type === "online" && active.id === q) {
      setViewHead({ icon: IC.globe, title: "YouTube", subtitle: "Search failed" });
      $("#trackList").innerHTML = `<div class="empty"><div class="empty-ico">${IC.alert}</div>${esc(String(e))}</div>`;
    }
  }
  // Resolve the artist card in the background (first page only).
  if (ytPage === 0) {
    invoke("yt_channel", { query: q }).then(ch => {
      if (ch && seq === _searchSeq && active.type === "online" && onlineQuery === q) { ytArtist = ch; if (ytArtistMode === "videos") renderOnlineResults(); }
    }).catch(() => {});
  }
}

// ─── Share over WiFi (LAN host ↔ client) ────────────────────────────────
// One device hosts its library over HTTP on the LAN; another connects with the
// host IP + a pairing code and streams / downloads. No account, no cloud.
let _remote = null; // { base, code, tracks: Map<path,track> } when connected
function shareKeyOf(t) {
  // Stable per-file key the host serves under (videoId or a path hash).
  const v = videoIdOf(t.path);
  if (v) return "v" + v;
  let h = 0; for (const c of t.path) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return "h" + h.toString(36);
}
function openShare() {
  toggleSidebar(false);
  $("#shareModal").hidden = false;
  refreshShareHost();
}
async function refreshShareHost() {
  try {
    const st = await invoke("share_status");
    $("#shareHostIdle").hidden = st.running;
    $("#shareHostOn").hidden = !st.running;
    if (st.running) {
      $("#shareAddr").textContent = `${st.ip} : ${st.port}`;
      $("#shareCode").textContent = st.code;
      $("#shareHostPort").value = st.port;
      $("#shareHostIp").value = $("#shareHostIp").value || st.ip;
    }
  } catch {}
}
async function shareHostStart() {
  if (!IS_NATIVE) { flash("Sharing needs the native app"); return; }
  // Only local files can be served (streams have no bytes to hand out).
  const local = library.filter(t => !isOnline(t.path));
  const files = local.map(t => ({ key: shareKeyOf(t), path: t.path }));
  const libExport = local.map(t => ({ ...t, _key: shareKeyOf(t) }));
  const btn = $("#shareHostStart"); btn.disabled = true; btn.textContent = "Starting…";
  try {
    const st = await invoke("share_start", {
      library: JSON.stringify(libExport),
      playlists: JSON.stringify(PL.getPlaylists()),
      files,
    });
    $("#shareHostInfo").textContent = `Sharing ${files.length} local track${files.length === 1 ? "" : "s"} + ${PL.getPlaylists().length} playlist${PL.getPlaylists().length === 1 ? "" : "s"}. Keep the app open.`;
    await refreshShareHost();
    flash(`Sharing on ${st.ip}:${st.port} — code ${st.code}`);
    const he = $("#shareHostErr"); if (he) { he.hidden = true; he.textContent = ""; }
  } catch (e) {
    const he = $("#shareHostErr");
    if (he) { he.hidden = false; he.textContent = `Could not start sharing: ${e}`; }
    flash(`Could not start sharing: ${e}`);
  }
  finally { btn.disabled = false; btn.textContent = "Start sharing"; }
}
async function shareHostStop() { try { await invoke("share_stop"); } catch {} refreshShareHost(); flash("Stopped sharing"); }
// Save a currently-streaming remote track to the local library (once).
const _remoteSaving = new Set();
async function shareSaveRemote(t) {
  if (!t?._remoteUrl || _remoteSaving.has(t.path)) return;
  const local = libraryLocalFor(videoIdOf(t.path));
  if (local) return; // already have it
  _remoteSaving.add(t.path);
  const vid = videoIdOf(t.path);
  const base = `${(t.artist || "Unknown").replace(/[\\/:*?"<>|]/g, "_")} - ${(t.title || "track").replace(/[\\/:*?"<>|]/g, "_")}`;
  const name = vid ? `${base} [${vid}].mp3` : `${base}.mp3`;
  const tid = taskStart("Saving from device", { detail: t.title || name });
  try {
    const file = await invoke("share_download", { url: t._remoteUrl, dir: S().downloadDir || "", name, id: vid || t.path });
    const dir = dirOf(file);
    // Do NOT silently add the destination folder to Sources — a download should
    // never twist the library's settings. The track list is refreshed by the
    // rescan regardless; whether the folder sticks around is the user's choice.
    await rescanFolder(dir);
    taskEnd(tid, { detail: "saved", ttl: 4000 });
  } catch (e) { taskEnd(tid, { status: "error", detail: String(e) }); }
  finally { _remoteSaving.delete(t.path); }
}
async function shareConnect() {
  if (!IS_NATIVE) { flash("Connecting needs the native app"); return; }
  // Smart input: the host shows "192.168.1.23 : 38291" — accept that whole
  // string (with or without spaces) pasted into the address field and split
  // out the port automatically; the code keeps digits only.
  let host = $("#shareHostIp").value.trim().replace(/\s+/g, "");
  let port = Number($("#shareHostPort").value) || 0;
  const hp = host.match(/^(.+?):(\d{2,5})$/);
  if (hp) { host = hp[1]; port = Number(hp[2]); $("#shareHostIp").value = host; $("#shareHostPort").value = port; }
  const code = $("#shareConnCode").value.trim().replace(/\D/g, "");
  if (!host) { $("#shareConnStatus").textContent = "Enter the host address shown on the other device."; return; }
  if (!port) { $("#shareConnStatus").textContent = "Enter the port (the number after the “:” on the host)."; return; }
  if (code.length !== 6) { $("#shareConnStatus").textContent = "Enter the 6-digit code shown on the host."; return; }
  const btn = $("#shareConnect"); btn.disabled = true; btn.textContent = "Connecting…";
  $("#shareConnStatus").textContent = "Connecting…";
  try {
    const data = await invoke("share_connect", { host, port, code });
    const remoteTracks = JSON.parse(data.library || "[]");
    const map = new Map();
    const tracks = remoteTracks.map(t => {
      const key = t._key || shareKeyOf(t);
      const streamUrl = `${data.base}/file/${key}?code=${encodeURIComponent(code)}`;
      // Give the remote track a distinct path so it doesn't collide with local.
      const rt = { ...t, path: "remote:" + key, _remoteUrl: streamUrl, _remoteKey: key, album: t.album || "Shared" };
      map.set(rt.path, rt); onlineIndex.set(rt.path, rt); return rt;
    });
    _remote = { base: data.base, code, tracks: map, saveLocal: $("#shareSaveLocal").checked };
    $("#shareModal").hidden = true;
    // Show the remote library as the current view.
    active = { type: "remote", id: host };
    markActive();
    setViewHead({ icon: IC.globe, title: `Shared from ${host}`, subtitle: `${tracks.length} track${tracks.length === 1 ? "" : "s"} streamed over WiFi` });
    $("#trackList").classList.remove("yt-grid");
    renderTracks(tracks, true);
    flash(`Connected — ${tracks.length} tracks`);
  } catch (e) {
    $("#shareConnStatus").textContent = String(e);
  } finally { btn.disabled = false; btn.textContent = "Connect"; }
}

// ─── Playlist detail window ─────────────────────────────────────────────
// A real preview (not a text blurb): the first N tracks (N = playlistPreviewCount
// setting) with thumbnails, an "Import" button, and a link to the full playlist
// on YouTube. Opened from a playlist search-result card.
let _plDetail = null;
async function openPlaylistDetail(p) {
  if (!p) return;
  _plDetail = p;
  const m = $("#plDetailModal");
  $("#plDetailTitle").textContent = p.title || "Playlist";
  $("#plDetailSub").textContent = `${p.author || "YouTube"}${p.count ? ` · ${p.count} track${p.count === 1 ? "" : "s"}` : ""}`;
  $("#plDetailLink").href = p.url;
  const cover = $("#plDetailCover");
  cover.style.backgroundImage = p.thumbnail ? `url("${p.thumbnail}")` : "";
  cover.classList.toggle("has-cover", !!p.thumbnail);
  proxyCovers(m);
  const cap = Math.max(1, Math.min(200, Number(S().playlistPreviewCount) || 25));
  $("#plDetailList").innerHTML = `<div class="nx-note">Loading first ${cap} tracks…</div>`;
  m.hidden = false;
  if (!IS_NATIVE) { $("#plDetailList").innerHTML = `<div class="nx-note">Preview needs the native app.</div>`; return; }
  try {
    const head = await invoke("yt_playlist_head", { url: p.url, count: cap });
    const tracks = (head.tracks || []).map(onlineFromResult);
    tracks.forEach(t => onlineIndex.set(t.path, t));
    _plDetail.previewTracks = tracks;
    if (!tracks.length) { $("#plDetailList").innerHTML = `<div class="nx-note">No tracks found.</div>`; return; }
    const more = p.count && p.count > tracks.length ? p.count - tracks.length : 0;
    $("#plDetailList").innerHTML = tracks.map(t =>
      `<div class="pd-row" data-pdplay="${esc(t.path)}">
        <div class="pd-thumb"${t.thumbnail ? ` style="background-image:url('${esc(t.thumbnail)}')"` : ""}></div>
        <div class="pd-meta"><div class="pd-t">${esc(t.title)}</div><div class="pd-s">${esc(t.artist)}${t.duration_secs ? " · " + fmtDur(t.duration_secs) : ""}</div></div>
      </div>`).join("") +
      (more ? `<a class="pd-more" href="${esc(p.url)}" target="_blank" rel="noopener">+ ${more} more — view the full playlist on YouTube ↗</a>` : "");
    $("#plDetailList").querySelectorAll("[data-pdplay]").forEach(el =>
      el.addEventListener("click", () => { const t = onlineIndex.get(el.dataset.pdplay); if (t) { queue = [t.path]; playFrom(0); } }));
    proxyCovers(m);
  } catch (e) {
    $("#plDetailList").innerHTML = `<div class="nx-note">Could not load: ${esc(String(e))}</div>`;
  }
}
function closePlaylistDetail() { $("#plDetailModal").hidden = true; _plDetail = null; }
async function importPlaylistDetail(save) {
  if (!_plDetail) return;
  const p = _plDetail;
  closePlaylistDetail();
  // Reuse the URL import flow (fetches the FULL playlist, respects follow/dl).
  openImport();
  $("#impUrl").value = p.url;
  await impFetch();
}

// ─── Playlist import from an external URL ───
let impTracks = [];
function openImport() {
  impTracks = [];
  $("#impUrl").value = ""; $("#impStatus").textContent = ""; $("#impList").innerHTML = "";
  $("#impDl").checked = S().autoSaveImports;
  $("#impFoot").hidden = true; $("#importModal").hidden = false;
  $("#impUrl").focus();
}
async function impFetch() {
  const url = $("#impUrl").value.trim();
  if (!url) return;
  if (!IS_NATIVE) { flash("Playlist import needs the native app"); return; }
  $("#impStatus").textContent = "Fetching tracks… (you can close this window — it'll be in the Activity badge)";
  $("#impList").innerHTML = ""; $("#impFoot").hidden = true;
  const btn = $("#impFetch"); btn.disabled = true;
  const tid = taskStart("Fetching playlist", { detail: url.length > 60 ? url.slice(0, 57) + "…" : url });
  try {
    const res = await invoke("yt_playlist", { url });
    impTracks = (res.tracks || []).map(onlineFromResult);
    if (!impTracks.length) { $("#impStatus").textContent = "No tracks found at this URL."; taskEnd(tid, { status: "error", detail: "no tracks found" }); return; }
    // Register metadata for everything fetched: this also repairs the display
    // of already-downloaded files from this playlist (title/artist/artwork).
    impTracks.forEach(t => onlineIndex.set(t.path, t));
    saveOnline();
    if (enrichLibrary()) { saveLibrary(); refreshView(); }
    $("#impStatus").textContent = `“${res.title}” — ${impTracks.length} tracks. Untick what you don't want.`;
    $("#impList").innerHTML = impTracks.map((t, i) =>
      `<label class="imp-item"><input type="checkbox" data-imp="${i}" checked>
        <img data-net="${esc(t.thumbnail)}" alt="" loading="lazy">
        <span class="imp-meta"><span class="t">${esc(t.title)}</span><span class="s">${esc(t.artist)}${t.duration_secs ? " · " + fmtDur(t.duration_secs) : ""}</span></span>
      </label>`).join("");
    proxyCovers($("#impList")); // raw network <img> never loads on Android
    const pls = PL.getPlaylists();
    $("#impDest").innerHTML =
      `<option value="__new">New playlist — “${esc(res.title)}”</option>` +
      pls.map(p => `<option value="${p.id}">${esc(p.name)}</option>`).join("");
    $("#impDest").dataset.title = res.title;
    $("#impDest").dataset.url = url;
    const alreadyFollowed = follows.some(f => f.url === url && f.enabled !== false);
    $("#impFollowYes").checked = alreadyFollowed || S().autoFollowImports;
    $("#impFollowNo").checked = !$("#impFollowYes").checked;
    $("#impFoot").hidden = false;
    updateImpCount();
    // Modal closed while fetching → park the ready picker in Activity.
    if ($("#importModal").hidden) {
      taskEnd(tid, {
        detail: `“${res.title}” — ${impTracks.length} tracks ready — click to pick`,
        onClick: () => { $("#importModal").hidden = false; },
      });
      flash(`Playlist “${res.title}” ready — see the Activity badge`);
    } else {
      taskEnd(tid, { detail: `${impTracks.length} tracks`, ttl: 4000 });
    }
  } catch (e) { $("#impStatus").textContent = `Import failed: ${e}`; taskEnd(tid, { status: "error", detail: String(e) }); }
  finally { btn.disabled = false; }
}
function updateImpCount() {
  const boxes = [...document.querySelectorAll("#impList [data-imp]")];
  const n = boxes.filter(c => c.checked).length;
  const followOnly = !n && $("#impFollowYes").checked;
  $("#impCount").textContent = `${n} of ${boxes.length} selected`;
  $("#impGo").innerHTML = followOnly ? `${ic(IC.repeat)} Follow only` : n ? `${ic(IC.dl)} Import ${n} track${n === 1 ? "" : "s"}` : `${ic(IC.dl)} Import`;
  $("#impGo").disabled = !n && !followOnly;
}
async function impGo() {
  const chosen = [...document.querySelectorAll("#impList [data-imp]")].filter(c => c.checked).map(c => impTracks[Number(c.dataset.imp)]);
  const following = $("#impFollowYes").checked;
  if (!chosen.length && !following) { flash("No tracks selected"); return; }
  let dest = $("#impDest").value;
  let downloadDir = "";
  if ($("#impDl").checked) {
    const existing = PL.getPlaylists().find(item => item.id === dest);
    downloadDir = await pickMusicDirectory(
      `Choose where “${existing?.name || $("#impDest").dataset.title || "Imported playlist"}” stores mp3 files`,
      existing?.downloadDir || S().downloadDir || "",
    );
    if (!downloadDir) return;
  }
  if (dest === "__new") dest = PL.createPlaylist($("#impDest").dataset.title, downloadDir).id;
  else if (downloadDir) PL.setDownloadDir(dest, downloadDir);
  PL.setSourceUrl(dest, $("#impDest").dataset.url); // enables follow-after-import
  for (const t of chosen) { onlineIndex.set(t.path, t); PL.addToPlaylist(dest, t.path); }
  if (S().autoLyrics) for (const t of chosen) queueLyricsLookup(t, t.path);
  await saveOnline();
  if (following) {
    // Everything fetched now counts as "known" — only FUTURE additions to the
    // playlist will be auto-added (respecting the tracks the user unticked).
    const pickedSet = new Set(chosen.map(t => t.path));
    addFollow({
      url: $("#impDest").dataset.url, title: $("#impDest").dataset.title,
      playlistId: dest, autoDownload: $("#impDl").checked || S().autoDownloadFollows,
      knownIds: impTracks.map(t => ytId(t.path)),
      skipIds: impTracks.filter(t => !pickedSet.has(t.path)).map(t => ytId(t.path)),
    });
  }
  renderPlaylists();
  $("#importModal").hidden = true;
  const nm = PL.getPlaylists().find(p => p.id === dest)?.name || "playlist";
  flash(chosen.length
    ? `Imported ${chosen.length} track${chosen.length === 1 ? "" : "s"} into “${nm}”${following ? " · following" : ""}`
    : `Following “${nm}” — new tracks will be added automatically`);
  openPlaylist(dest);
  if ($("#impDl").checked && chosen.length) downloadTracks(chosen.map(t => t.path), false, downloadDir); // background batch
}

// ─── Download manager (queue + action bar, cancelable) ───
const dlQueue = []; // {path, id, title, status: queued|active|done|error|canceled, pct, tries, err}
let dlRunning = false, dlStopAll = false, dlNotice = "";

// Persist + redraw at most once every DL_FLUSH_MS while a batch is running,
// instead of once per completed track. `flushDlNow` is the durable drain; until
// it succeeds, completed entries remain in dlqueue and recover on next launch.
const DL_FLUSH_MS = 1500;
let _dlFlushT = null, _dlFlushPending = false, _dlFlushInFlight = null;
function scheduleDlFlush() {
  _dlFlushPending = true;
  if (_dlFlushT) return;
  _dlFlushT = setTimeout(() => { _dlFlushT = null; flushDlNow(); }, DL_FLUSH_MS);
}
async function flushDlNow() {
  if (_dlFlushT) { clearTimeout(_dlFlushT); _dlFlushT = null; }
  if (_dlFlushInFlight) {
    const inFlight = _dlFlushInFlight;
    const saved = await inFlight;
    if (_dlFlushInFlight === inFlight) _dlFlushInFlight = null;
    if (!saved) return false;
    return _dlFlushPending ? flushDlNow() : true;
  }
  if (!_dlFlushPending) return true;
  _dlFlushPending = false;
  const committing = dlQueue.filter(d => d.status === "done" && !d.committed);
  _dlFlushInFlight = (async () => {
    try {
      // A finished download is one durable transaction: local-library row,
      // playlist yt: -> file pointer, and metadata. The resume-queue entry is
      // cleared only AFTER all three stores have landed on disk.
      await Promise.all([
        saveLibrary({ strict: true }),
        PL.persist({ strict: true }),
        saveOnline({ strict: true }),
      ]);
      for (const d of committing) d.committed = true;
      try { await saveDlQueueStrict(); }
      catch (error) {
        for (const d of committing) d.committed = false;
        throw error;
      }
      return true;
    } catch (error) {
      _dlFlushPending = true;
      if (!_dlFlushT) _dlFlushT = setTimeout(() => { _dlFlushT = null; flushDlNow(); }, DL_FLUSH_MS);
      console.error("[download] durable commit:", error);
      flash("Download saved, but its library update will retry automatically");
      return false;
    }
  })();
  const saved = await _dlFlushInFlight;
  _dlFlushInFlight = null;
  renderPlaylists();
  refreshView();
  return saved;
}
const sleep = (ms) => new Promise(r => setTimeout(r, ms));
// Only these errors are worth retrying: YouTube throttling/bot-check, the
// format-availability roulette, or network blips. EVERYTHING else (copyright
// claims, private/deleted, geo-block, age, premium…) is final — retrying just
// wastes quota and time.
const DL_TRANSIENT = [
  "not a bot", "sign in to confirm you", "429", "too many requests", "rate limit", "rate-limited",
  "http error 403", "format is not available", "no video formats",
  "unable to download", "connection", "timed out", "timeout", "temporary failure", "network", "getaddrinfo",
  "dns", "lookup address", "failed to lookup", "resolve dns", "dns error",
];
function dlTransientErr(msg) { const m = String(msg).toLowerCase(); return DL_TRANSIENT.some(s => m.includes(s)); }
const DL_ICON = { queued: IC.clock, active: IC.dl, done: IC.check, error: IC.alert, canceled: IC.slash };
// Permanently-unavailable videos (Premium-only, deleted, private, geo…):
// remembered across batches and restarts so they are never attempted again.
let dlBlock = {};
async function loadDlBlock() {
  const raw = await storeLoad("dlblock");
  if (raw) { try { dlBlock = JSON.parse(raw) || {}; } catch {} }
}
function saveDlBlock() { void storeSaveQuietly("dlblock", JSON.stringify(dlBlock)); }

// Deleted-on-purpose downloads ("suppressed", by videoId): the user erased the
// local file, so re-imports, folder scans and follow checks must never slide
// the online entry back in on its own. Explicitly playing/downloading the
// stream lifts it. Persisted like dlBlock.
let suppressedSet = new Set();
async function loadSuppressed() {
  const raw = await storeLoad("suppressed");
  if (raw) { try { const a = JSON.parse(raw); if (Array.isArray(a)) suppressedSet = new Set(a); } catch {} }
}
function saveSuppressed() { void storeSaveQuietly("suppressed", JSON.stringify([...suppressedSet])); }

// New tracks the user REFUSED in the "Download N new tracks?" prompt: never
// proposed again (a later explicit download clears the memory).
let dlDeclined = new Set();
async function loadDeclined() {
  const raw = await storeLoad("declined");
  if (raw) { try { const a = JSON.parse(raw); if (Array.isArray(a)) dlDeclined = new Set(a); } catch {} }
}
function saveDeclined() { void storeSaveQuietly("declined", JSON.stringify([...dlDeclined])); }

// ─── Blocked tracks ─────────────────────────────────────────────────────
// A track can be "blocked" — hidden everywhere and unplayable (skipped in the
// queue) until unblocked, even if it's saved locally. Keyed by videoId when
// the track has one (so the local file AND its yt: alias are both blocked),
// else by path. Persisted in store "blocked". A setting reveals them (greyed).
let blockedKeys = new Set();
async function loadBlocked() {
  const raw = await storeLoad("blocked");
  if (raw) { try { const a = JSON.parse(raw); if (Array.isArray(a)) blockedKeys = new Set(a); } catch {} }
}
async function saveBlocked({ strict = false } = {}) {
  try {
    await storeSave("blocked", JSON.stringify([...blockedKeys]));
  } catch (error) {
    if (strict) throw error;
    console.error("[blocked] save:", error);
  }
}
function blockKeyOf(p) { const v = videoIdOf(p); return v ? "id:" + v : "path:" + p; }
function isBlocked(p) { return blockedKeys.has(blockKeyOf(p)); }
function setBlocked(paths, on) {
  for (const p of paths) { const k = blockKeyOf(p); if (on) blockedKeys.add(k); else blockedKeys.delete(k); }
  saveBlocked();
}

let cleanupBusy = false;
function isCleanupLocal(path) { return !isOnline(path) && !String(path || "").startsWith("remote:"); }
function cleanupItems(paths, failed = new Set(), bytesByPath = new Map()) {
  return paths.map(path => ({
    path,
    local: isCleanupLocal(path),
    bytes: bytesByPath.get(path) || 0,
    failed: failed.has(path),
  }));
}
function cleanupButtonsDisabled(on) {
  document.querySelectorAll("[data-cleanup-action]").forEach(button => { button.disabled = on; });
}
async function runCleanup(action) {
  if (cleanupBusy) return;
  cleanupBusy = true;
  cleanupButtonsDisabled(true);
  try { await action(); }
  catch (error) {
    console.error("[cleanup]", error);
    diagnostics.record("error", "cleanup", "action_failed", error);
    flash("Cleanup failed — see Diagnostics");
  } finally {
    cleanupBusy = false;
    cleanupButtonsDisabled(false);
  }
}
function applyCleanupQueue(removed) {
  const next = removeQueuePaths(queue, curIndex, removed);
  return applyCleanupQueueState(next);
}
function applyDuplicateCleanupQueue(replacements) {
  return applyCleanupQueueState(rewriteQueuePaths(queue, curIndex, replacements, new Set()));
}
function applyCleanupQueueState(next) {
  queue = next.queue;
  preIndex = -1;
  expectedQueued = 1;
  curIndex = next.currentIndex;
  return next;
}
async function settleCleanupQueue(next, generation) {
  if (!cleanupPlaybackGeneration.isCurrent(generation)) return;
  if (next.activeRemoved || next.activeChanged) {
    if (next.currentIndex >= 0) await hardPlay(next.currentIndex);
    else {
      try { await invoke("stop"); } catch {}
      if (!cleanupPlaybackGeneration.isCurrent(generation)) return;
      playing = false;
      stopPolling();
      updateNowPlaying(null, "");
      setPlayIcon(false);
      updatePlayingRow();
      mediaPlayback();
      setCurrentArtwork("");
    }
  } else {
    if (!cleanupPlaybackGeneration.isCurrent(generation)) return;
    if (curIndex >= 0) await schedulePreload();
  }
}
// `scope`: only these paths (one playlist's). Without it, everything known.
async function deleteBlockedTracks(scope = null) {
  const playlists = PL.getPlaylists();
  const candidates = Array.isArray(scope) ? [...scope] : [
    ...library.map(track => track.path),
    ...onlineIndex.keys(),
    ...playlists.flatMap(playlist => playlist.paths || []),
    ...queue,
  ];
  const blockKeyByPath = new Map(candidates.map(path => [path, blockKeyOf(path)]));
  const paths = collectBlockedPaths(candidates, blockedKeys, blockKeyByPath);
  const preview = buildCleanupSummary(cleanupItems(paths));
  if (!preview.entries) { flash("No blocked tracks to delete"); return; }
  if (!await askConfirm(
    "Delete blocked tracks?",
    `This removes ${preview.entries} blocked entries and ${preview.files} local files permanently.`,
    "Delete",
  )) return;

  const playbackGeneration = cleanupPlaybackGeneration.current();

  const removed = new Set();
  const failed = new Set();
  for (const path of paths) {
    if (!isCleanupLocal(path)) { removed.add(path); continue; }
    try {
      await deleteLocalFile(path);
      removed.add(path);
    } catch (error) {
      failed.add(path);
      console.error("[cleanup] blocked delete", path, error);
      diagnostics.record("error", "cleanup", "blocked_delete_failed", error);
    }
  }

  const libraryBefore = library.length;
  library = library.filter(track => !removed.has(track.path));
  const libraryChanged = library.length !== libraryBefore;
  let onlineChanged = false;
  for (const path of removed) if (onlineIndex.delete(path)) onlineChanged = true;
  let playlistsChanged = false;
  for (const playlist of playlists) {
    const nextPaths = playlist.paths.filter(path => !removed.has(path));
    if (nextPaths.length !== playlist.paths.length) {
      playlist.paths = nextPaths;
      playlistsChanged = true;
    }
  }
  // A key is shared by every copy of a song (stream, downloaded file, other
  // playlists). Deleting one playlist's entries must leave the others blocked.
  const nextBlockedKeys = Array.isArray(scope) ? blockedKeys : clearSuccessfulBlockKeys(blockedKeys, removed, failed, blockKeyByPath);
  const blockedChanged = nextBlockedKeys.size !== blockedKeys.size
    || [...nextBlockedKeys].some(key => !blockedKeys.has(key));
  blockedKeys = nextBlockedKeys;
  // Never let a deletion finishing after a newer play selection rewrite the
  // queue or restart an older track. The other references remain safe to fix.
  const queueState = removed.size && cleanupPlaybackGeneration.isCurrent(playbackGeneration)
    ? applyCleanupQueue(removed)
    : null;

  await persistInOrder([
    ...(libraryChanged ? [() => saveLibrary({ strict: true })] : []),
    ...(onlineChanged ? [() => saveOnline({ strict: true })] : []),
    ...(playlistsChanged ? [() => PL.persist({ strict: true })] : []),
    ...(blockedChanged ? [() => saveBlocked({ strict: true })] : []),
    ...(queueState ? [() => persistCleanupPlayback(playbackGeneration)] : []),
  ]);
  if (queueState) await settleCleanupQueue(queueState, playbackGeneration);
  renderPlaylists();
  refreshView();
  const summary = buildCleanupSummary(cleanupItems(paths, failed));
  flash(`Removed ${summary.entries} blocked entr${summary.entries === 1 ? "y" : "ies"} · ${summary.failed} failed`);
}
async function cleanupRoots() {
  const roots = [...folders, S().sharedTracksDir, ...PL.getPlaylists().map(playlist => playlist.downloadDir)];
  const downloadRoot = await invoke("yt_cleanup_download_root", { dir: String(S().downloadDir || "") });
  if (downloadRoot) roots.push(downloadRoot);
  const uniqueRoots = [...new Set(roots.filter(Boolean))];
  if (uniqueRoots.length && IS_NATIVE) await invoke("register_roots", { paths: uniqueRoots });
  return uniqueRoots;
}
async function deleteDuplicateFiles() {
  const roots = await cleanupRoots();
  if (!roots.length) { flash("No registered music folders to scan"); return; }
  const groups = await invoke("find_duplicate_files", { roots });
  const plan = chooseDuplicatePlan(groups || [], PL.getPlaylists());
  const removable = plan.flatMap(group => group.remove);
  if (!removable.length) { flash("No exact duplicate files found"); return; }
  const bytesByPath = new Map();
  for (const group of groups || []) for (const path of group.paths || []) bytesByPath.set(path, Number(group.bytes) || 0);
  const preview = buildCleanupSummary(cleanupItems(removable, new Set(), bytesByPath));
  if (!await askConfirm(
    "Delete duplicate files?",
    `${plan.length} duplicate groups contain ${preview.files} removable files (${preview.bytes} bytes).`,
    "Delete",
  )) return;

  const playbackGeneration = cleanupPlaybackGeneration.current();
  const outcomes = await invoke("confirm_delete_duplicates", { deletions: plan });
  const { replacements, failures } = duplicateConfirmationResults(plan, outcomes);
  const failed = new Set(failures.keys());
  for (const [path, error] of failures) {
    console.error("[cleanup] duplicate delete", path, error);
    diagnostics.record("error", "cleanup", "duplicate_delete_failed", error);
  }
  if (replacements.size) {
    const removed = new Set();
    const playlists = PL.getPlaylists();
    let playlistsChanged = false;
    for (const playlist of playlists) {
      const nextPaths = rewritePaths(playlist.paths, replacements, removed);
      if (nextPaths.length !== playlist.paths.length || nextPaths.some((path, index) => path !== playlist.paths[index])) {
        playlist.paths = nextPaths;
        playlistsChanged = true;
      }
    }
    let libraryChanged = false;
    library = library.map(track => {
      const path = replacements.get(track.path);
      if (!path) return track;
      libraryChanged = true;
      return { ...track, path };
    });
    _localOk.clear();
    _localIdx.built = false;
    const queueState = cleanupPlaybackGeneration.isCurrent(playbackGeneration)
      ? applyDuplicateCleanupQueue(replacements)
      : null;
    await persistInOrder([
      ...(libraryChanged ? [() => saveLibrary({ strict: true })] : []),
      ...(playlistsChanged ? [() => PL.persist({ strict: true })] : []),
      ...(queueState ? [() => persistCleanupPlayback(playbackGeneration)] : []),
    ]);
    if (queueState) await settleCleanupQueue(queueState, playbackGeneration);
  }
  renderPlaylists();
  refreshView();
  const summary = buildCleanupSummary(cleanupItems(removable, failed, bytesByPath));
  flash(`Removed ${summary.files} duplicate file${summary.files === 1 ? "" : "s"} (${summary.bytes} bytes) · ${summary.failed} failed`);
}
async function removePlaylistDuplicates() {
  const selectedPlaylist = $("#setCleanupPlaylist")?.value || "__all";
  const playlists = selectedPlaylist === "__all"
    ? PL.getPlaylists()
    : PL.getPlaylists().filter(playlist => playlist.id === selectedPlaylist);
  const changes = [];
  let removed = 0;
  for (const playlist of playlists) {
    const identityByPath = new Map();
    for (const path of playlist.paths) {
      const track = trackByPath(path);
      identityByPath.set(path, trackKey(track) || blockKeyOf(path) || path);
    }
    const deduped = dedupePlaylistPaths(playlist.paths, identityByPath);
    if (deduped.removed) {
      changes.push({ playlist, paths: deduped.paths });
      removed += deduped.removed;
    }
  }
  if (!removed) { flash("No playlist duplicates to remove"); return; }
  if (!await askConfirm(
    "Remove playlist duplicates?",
    `This removes ${removed} duplicate playlist entr${removed === 1 ? "y" : "ies"}.`,
    "Remove",
  )) return;
  for (const change of changes) change.playlist.paths = change.paths;
  await PL.persist({ strict: true });
  renderPlaylists();
  refreshView();
  flash(`Removed ${removed} playlist duplicate${removed === 1 ? "" : "s"}`);
}
// Drop blocked tracks from a list unless the user chose to reveal them.
function filterBlocked(list) {
  // Nothing is blocked in the common case — skip the whole pass (it runs a
  // regex per track, on every render).
  if (!blockedKeys.size || S().showBlocked) return list;
  return list.filter(t => !isBlocked(t.path));
}
async function autoBlockUnplayableTrack(path, reason = "") {
  if (!path) return;
  if (!isOnline(path)) {
    // "Could not play it" is NOT "the file is gone". An audio device grabbed in
    // exclusive mode, headphones unplugged mid-track, a decoder hiccup or a file
    // locked by another program all landed here — and each one permanently
    // deleted a local track from the library and rewrote its playlist entry to a
    // yt: stream. Ask the filesystem before destroying anything.
    if (IS_NATIVE) {
      let st = -1;
      try { st = await invoke("fs_exists", { path }); } catch {}
      if (st !== 0 && st !== false) {
        flash(reason ? `Playback failed (${reason}) — the file is still there` : "Playback failed — the file is still there");
        return;
      }
    }
    // Local file really is missing: purge from library and revert playlists.
    library = library.filter(x => x.path !== path);
    saveLibrary();
    const vid = videoIdOf(path);
    if (vid) PL.replacePath(path, "yt:" + vid);
  } else {
    setBlocked([path], true);
  }
  flash(reason ? `Track unplayable (${reason}) — automatically updated` : "Track unplayable — automatically updated");
  refreshView();
}

// ─── Resume unfinished downloads (Settings → Downloads) ───
// Persist the still-pending set so a relaunch can re-queue them; yt-dlp resumes
// any leftover .part file on its own. Only writes when the pending set changes.
let _dlqSig = "";
function pendingDlQueue() {
  return dlQueue.filter(d => d.status === "queued" || d.status === "active" || (d.status === "done" && !d.committed))
    .map(d => ({ path: d.path, id: d.id, title: d.title, dir: d.dir || "" }));
}
async function saveDlQueueStrict() {
  const pending = S().resumeDownloads ? pendingDlQueue() : [];
  const sig = pending.map(p => `${p.path}\u0000${p.dir}`).join("|");
  await storeSave("dlqueue", pending.length ? JSON.stringify(pending) : "");
  _dlqSig = sig;
}
function saveDlQueue() {
  if (!S().resumeDownloads) { if (_dlqSig) { _dlqSig = ""; void storeSaveQuietly("dlqueue", ""); } return; }
  const pending = pendingDlQueue();
  const sig = pending.map(p => `${p.path}\u0000${p.dir}`).join("|");
  if (sig === _dlqSig) return;
  void storeSaveQuietly("dlqueue", pending.length ? JSON.stringify(pending) : "")
    .then(() => { _dlqSig = sig; });
}
async function resumeDownloads() {
  if (!S().resumeDownloads) return;
  const raw = await storeLoad("dlqueue");
  if (!raw) return;
  let items; try { items = JSON.parse(raw); } catch { return; }
  if (!Array.isArray(items) || !items.length) return;
  for (const it of items) {
    if (it.path && !onlineIndex.has(it.path)) {
      onlineIndex.set(it.path, { path: it.path, id: it.id, title: it.title || it.path, artist: "", album: "YouTube", duration_secs: 0, gain: 1, thumbnail: "" });
    }
  }
  // Don't re-download what's already on disk: resumeDownloads runs on EVERY app
  // start, and re-queueing blindly re-downloaded everything each launch (the
  // backend's own disk check would catch it, but only AFTER a wasteful resolve).
  // Check both the library index AND, for robustness, skip nothing that still
  // has an unfinished .part — yt-dlp resumes that on its own.
  const todo = items.filter(it => it.path && isOnline(it.path) && !libraryLocalFor(it.id));
  const paths = todo.map(it => it.path);
  const skipped = items.length - todo.length;
  if (paths.length) {
    for (const item of todo) downloadTracks([item.path], false, item.dir || "");
    flash(`Resuming ${paths.length} download${paths.length === 1 ? "" : "s"}${skipped ? ` · ${skipped} already on disk` : ""}…`);
  }
}

// ─── Background tasks (search, imports, refreshes) ─────────────────────────
// Same UX as downloads: anything long-running lives in the Activity drawer
// (badge in the bottom bar), never holds the UI hostage, cancellable when the
// underlying work can stop. Rows reuse the .dl-row look.
const bgTasks = new Map(); // id → { label, detail, status: run|done|error, pct, cancel, onClick }
let _taskSeq = 0;
function taskStart(label, opts = {}) {
  const id = `task-${++_taskSeq}`;
  bgTasks.set(id, { label, detail: opts.detail || "", status: "run", pct: opts.pct ?? null, cancel: opts.cancel || null, onClick: null });
  dlRender();
  return id;
}
// Progress ticks patch the open row in place — no full drawer re-render.
function taskUpdate(id, patch) {
  const t = bgTasks.get(id);
  if (!t) return;
  Object.assign(t, patch);
  const row = $("#dlList")?.querySelector(`[data-task="${id}"]`);
  if (!row) return;
  row.querySelector(".dl-name").textContent = t.detail ? `${t.label} — ${t.detail}` : t.label;
  if (t.pct != null) {
    const i = row.querySelector(".dl-prog i"); if (i) i.style.width = `${t.pct}%`;
    const p = row.querySelector(".dl-pct"); if (p) p.textContent = `${Math.round(t.pct)}%`;
  }
}
function taskDrop(id) { if (bgTasks.delete(id)) dlRender(); }
function taskEnd(id, { status = "done", detail = "", onClick = null, ttl = 12000 } = {}) {
  const t = bgTasks.get(id);
  if (!t) return;
  Object.assign(t, { status, detail, pct: status === "done" ? 100 : t.pct, cancel: null, onClick });
  dlRender();
  // Clickable results stick around longer so they can actually be clicked.
  setTimeout(() => { if (bgTasks.get(id) === t && t.status !== "run") taskDrop(id); }, onClick ? ttl * 5 : ttl);
}
function taskRow(id, t) {
  const st = t.status === "run" ? "active" : t.status;
  return `<div class="dl-row task-row ${st} ${t.onClick ? "clickable" : ""}" data-task="${id}" title="${esc(t.detail || t.label)}">
      <span class="dl-ico">${t.status === "run" ? IC.radio : t.status === "done" ? IC.check : IC.alert}</span>
      <span class="dl-name">${esc(t.detail ? `${t.label} — ${t.detail}` : t.label)}</span>
      <span class="dl-prog"><i style="width:${t.status === "done" ? 100 : (t.pct ?? (t.status === "run" ? 0 : 100))}%"></i></span>
      <span class="dl-pct">${t.status === "run" ? (t.pct != null ? Math.round(t.pct) + "%" : "…") : t.status === "done" ? "done" : "failed"}</span>
      ${t.cancel ? `<button class="dl-x" data-tskx="${id}" title="Cancel">${IC.x}</button>` : ""}
    </div>`;
}

// yt-dlp returns walls of text like:
//   "ERROR: [youtube] Jk3RAtzZilU: This video is only available to Music
//    Premium members | unplayable! This video is only available to Music Prem"
// — the id, the repetition and the truncation bury the one useful word. This
// reduces it to a short label; the raw message stays in the row's title
// attribute for anyone wanting the detail.
const DL_ERR_LABELS = [
  [/music premium/i,                                   "Premium only"],
  [/private video/i,                                   "Private"],
  [/(has been removed|video unavailable|not available)/i, "Unavailable"],
  [/(age.?restrict|confirm your age)/i,                "Age-restricted"],
  [/(not available in your country|geo|blocked in)/i,  "Blocked in your region"],
  [/copyright/i,                                       "Copyright claim"],
  [/(sign in to confirm you.?re not a bot|captcha)/i,  "Bot check"],
  [/(429|too many requests|rate.?limit)/i,             "Rate-limited"],
  [/members.?only|join this channel/i,                 "Members only"],
  [/live (stream|event)/i,                             "Live stream"],
  [/storage cap/i,                                     "Storage cap"],
  [/(network|timed out|connection|dns)/i,              "Network error"],
  [/(permission denied|access is denied|eacces)/i,     "Permission denied"],
];
function dlErrLabel(raw) {
  if (!raw) return "";
  for (const [re, label] of DL_ERR_LABELS) if (re.test(raw)) return label;
  // Unknown: strip the prefix and the id, then clip rather than spreading 140
  // characters of trace across a list row.
  const cleaned = String(raw)
    .replace(/^ERROR:\s*/i, "")
    .replace(/^\[[^\]]+\]\s*/, "")
    .replace(/^[A-Za-z0-9_-]{11}:\s*/, "")
    .split("|")[0]
    .trim();
  return cleaned.length > 48 ? cleaned.slice(0, 45) + "…" : cleaned;
}

function dlRow(d) {
  const badge = d.permanent ? IC.slash : DL_ICON[d.status];
  const cover = d.thumbnail
    ? `<span class="dl-cover has-cover" style="background-image:url('${esc(d.thumbnail)}')"></span>`
    : `<span class="dl-cover">${badge}</span>`;
  return `
    <div class="dl-row ${d.status}" data-path="${esc(d.path)}" data-id="${esc(d.id)}" title="${esc(d.err || d.title)}">
      ${cover}
      <span class="dl-name">${esc(d.title)}${d.status === "error" && d.err ? `<span class="dl-err">${esc(dlErrLabel(d.err))}</span>` : ""}</span>
      <span class="dl-prog"><i style="width:${d.status === "done" ? 100 : (d.pct || 0)}%"></i></span>
      <span class="dl-pct">${d.status === "active" ? (d.pct || 0) + "%" : d.status}</span>
      ${d.status === "queued" || d.status === "active" ? `<button class="dl-x" data-dlx="${esc(d.path)}" title="Cancel">${IC.x}</button>` : ""}
    </div>`;
}
let dlOpen = false; // drawer is opt-in: nothing pops up on its own
function dlRender() {
  saveDlQueue(); // persist the pending set whenever it changes
  const bar = $("#dlBar"), tog = $("#dlToggle");
  if (!dlQueue.length && !bgTasks.size) { bar.hidden = true; tog.hidden = true; dlOpen = false; tog.classList.remove("active"); tog.setAttribute("aria-pressed", "false"); return; }
  const n = { done: 0, error: 0, canceled: 0, queued: 0, active: 0 };
  for (const d of dlQueue) n[d.status]++;
  const tRun = [...bgTasks.values()].filter(t => t.status === "run").length;
  const busy = n.queued + n.active > 0 || tRun > 0;
  // Discreet badge at the edge — the panel only opens when the user clicks it.
  tog.hidden = false;
  tog.classList.toggle("busy", busy);
  // Colour code for the overall state, readable without opening the drawer:
  //   purple  running        amber  finished with cancellations
  //   red     some failed    green  everything went through
  // Only "running" pulses: a dot still blinking once the batch is over pulls
  // the eye for nothing.
  const tone = busy ? "run" : n.error ? "err" : n.canceled ? "warn" : "ok";
  for (const t of ["run", "err", "warn", "ok"]) tog.classList.toggle("tone-" + t, t === tone);
  $("#dlBadge").textContent = dlQueue.length
    ? `${n.done}/${dlQueue.length}${busy ? "" : " ✓"}`
    : (tRun ? `${tRun}⋯` : "✓");
  tog.title = (dlQueue.length ? `Downloads — ${n.done}/${dlQueue.length} saved` : "Activity") +
    (tRun ? ` · ${tRun} task${tRun === 1 ? "" : "s"} running` : "") +
    (n.error ? ` · ${n.error} failed` : "") + (dlNotice ? ` · ${dlNotice}` : "") + " (click to open)";
  bar.hidden = !dlOpen;
  tog.classList.toggle("active", dlOpen);
  tog.setAttribute("aria-pressed", String(dlOpen));
  if (!dlOpen) return;
  $("#dlTitle").textContent =
    (bgTasks.size ? `Activity${tRun ? ` — ${tRun} running` : ""}${dlQueue.length ? " · " : ""}` : "") +
    (dlQueue.length
      ? (busy && n.queued + n.active > 0 ? `Downloading… ${n.done}/${dlQueue.length}` : `Downloads — ${n.done}/${dlQueue.length} saved`) +
        (n.error ? ` · ${n.error} failed` : "") + (n.canceled ? ` · ${n.canceled} canceled` : "") +
        (dlNotice ? ` · ${dlNotice}` : "")
      : "");
  $("#dlAction").innerHTML = n.queued + n.active > 0 ? `${ic(IC.stop)} Stop all` : `${ic(IC.trash)} Clear`; // tasks cancel via their own ✕
  // Only rate-limit failures + canceled are retriable; final refusals
  // (copyright/private/geo…) stay out — retrying them can't succeed.
  const retriable = dlQueue.filter(d => d.status === "canceled" || (d.status === "error" && !d.permanent)).length;
  const dlBusy = n.queued + n.active > 0;
  $("#dlRetry").hidden = dlBusy || !retriable;
  if (retriable) $("#dlRetry").innerHTML = `${ic(IC.refresh)} Retry ${retriable}`;
  // Blocked/skipped tracks (copyright/private/geo… or wrongly-blocked while
  // downloads were broken) can be force-retried — unblocks + requeues them.
  const blocked = dlQueue.filter(d => d.status === "error" && d.permanent).length;
  $("#dlRetryBlocked").hidden = dlBusy || !blocked;
  if (blocked) $("#dlRetryBlocked").innerHTML = `${ic(IC.slash)} Retry blocked ${blocked}`;

  // Windowed render: active + next queued + recent finished — never 1000+ rows.
  const active = dlQueue.filter(d => d.status === "active");
  const queued = dlQueue.filter(d => d.status === "queued");
  const finished = dlQueue.filter(d => !["queued", "active"].includes(d.status));
  // Split into sections: a list where successes, failures and pending runs
  // together forces you to read every row to know where the batch stands.
  const done = finished.filter(d => d.status === "done");
  const failed = finished.filter(d => d.status === "error");
  const canceled = finished.filter(d => d.status === "canceled");
  const head = (label, count, kind) =>
    count ? `<div class="dl-head ${kind}">${label} <span class="dl-count">${count}</span></div>` : "";

  const parts = [
    ...[...bgTasks.entries()].map(([id, t]) => taskRow(id, t)),

    head("In progress", active.length, "run"),
    ...active.map(dlRow),

    head("Waiting", queued.length, "wait"),
    ...queued.slice(0, 12).map(dlRow),
    queued.length > 12 ? `<div class="dl-more">… ${queued.length - 12} more waiting</div>` : "",

    // Failures come before successes: those are the actionable ones.
    head("Failed", failed.length, "err"),
    ...failed.slice(-8).reverse().map(dlRow),
    failed.length > 8 ? `<div class="dl-more">… ${failed.length - 8} more failed</div>` : "",

    head("Canceled", canceled.length, "warn"),
    ...canceled.slice(-4).reverse().map(dlRow),

    head("Saved", done.length, "ok"),
    ...done.slice(-8).reverse().map(dlRow),
    done.length > 8 ? `<div class="dl-more">… ${done.length - 8} more saved</div>` : "",
  ];
  $("#dlList").innerHTML = parts.join("");
  proxyCovers($("#dlList"));
  $("#dlList").querySelectorAll("[data-tskx]").forEach(b => b.addEventListener("click", (e) => {
    e.stopPropagation();
    const t = bgTasks.get(b.dataset.tskx);
    if (t?.cancel) { try { t.cancel(); } catch {} taskUpdate(b.dataset.tskx, { detail: "canceling…" }); }
  }));
  $("#dlList").querySelectorAll(".task-row.clickable").forEach(el => el.addEventListener("click", () => {
    const t = bgTasks.get(el.dataset.task);
    if (!t?.onClick) return;
    bgTasks.delete(el.dataset.task);
    dlOpen = false; dlRender();
    t.onClick();
  }));
  $("#dlList").querySelectorAll("[data-dlx]").forEach(b => b.addEventListener("click", () => dlCancel(b.dataset.dlx)));
  $("#dlList").querySelectorAll(".dl-row[data-path]").forEach(el => el.addEventListener("contextmenu", e => { e.preventDefault(); openDlCtx(e.clientX, e.clientY, el.dataset.path); }));
}
function dlProgress(id, pct) {
  const d = dlQueue.find(x => x.status === "active" && x.id === id);
  if (!d) return;
  // Monotonic per track: yt-dlp reports several download phases (audio, then
  // the thumbnail for embedding), each 0→100 — without the clamp the bar
  // visibly jumped backwards between phases.
  d.pct = Math.max(d.pct || 0, Math.max(0, Math.min(100, pct)));
  // Multiple rows can be active at once — route the update to the matching id.
  const row = [...($("#dlList")?.querySelectorAll(".dl-row.active") || [])].find(r => r.dataset.id === id);
  if (row) { row.querySelector(".dl-prog i").style.width = d.pct + "%"; row.querySelector(".dl-pct").textContent = d.pct + "%"; }
}
function dlCancel(path) {
  const d = dlQueue.find(x => x.path === path && (x.status === "queued" || x.status === "active"));
  if (!d) return;
  if (d.status === "queued") { d.status = "canceled"; dlRender(); }
  else invoke("yt_cancel", { id: d.id }).catch(() => {});
}
function dlStop() {
  if (dlQueue.some(d => d.status === "queued" || d.status === "active")) {
    dlStopAll = true;
    dlQueue.forEach(d => { if (d.status === "queued") d.status = "canceled"; });
    // Multiple downloads can be in flight at once — cancel every active one.
    for (const act of dlQueue.filter(d => d.status === "active")) invoke("yt_cancel", { id: act.id }).catch(() => {});
    dlRender();
  } else {
    // Clear: drop finished downloads AND finished background tasks.
    dlQueue.length = 0;
    for (const [id, t] of bgTasks) if (t.status !== "run") bgTasks.delete(id);
    dlRender();
  }
}
// Right-click actions on a download row.
function openDlCtx(x, y, path) {
  const d = dlQueue.find(v => v.path === path);
  if (!d) return;
  const menu = $("#ctxMenu");
  const parts = [];
  if ((d.status === "error" && !d.permanent) || d.status === "canceled") parts.push(`<div class="ctx-item" data-a="retry">${ic(IC.refresh)}Retry this track</div>`);
  else if (d.status === "error" && d.permanent) parts.push(`<div class="ctx-item" data-a="force">${ic(IC.refresh)}Retry anyway (unblock)</div>`);
  if (d.status === "queued" || d.status === "active") parts.push(`<div class="ctx-item" data-a="cancel">${ic(IC.x)}Cancel</div>`);
  parts.push(`<div class="ctx-item" data-a="drop">Remove from this list</div>`);
  parts.push(`<div class="ctx-sep"></div>`);
  parts.push(`<div class="ctx-item ctx-danger" data-a="unpl">Remove from playlists</div>`);
  menu.innerHTML = parts.join("");
  placeCtx(menu, x, y);
  menu.querySelectorAll("[data-a]").forEach(it => it.addEventListener("click", async () => {
    const a = it.dataset.a;
    closeCtx();
    if (a === "retry" || a === "force") {
      if (a === "force") { d.permanent = false; delete dlBlock[d.id]; saveDlBlock(); }
      d.status = "queued"; d.pct = 0; d.err = ""; d.tries = 0; dlRender(); if (!dlRunning) dlPump();
    }
    else if (a === "cancel") dlCancel(path);
    else if (a === "drop") {
      if (d.status === "active") dlCancel(path);
      const at = dlQueue.indexOf(d);
      if (at >= 0) dlQueue.splice(at, 1);
      dlRender();
    }
    else if (a === "unpl") {
      if (!await askConfirm("Remove this track from all playlists?", d.title, "Remove")) return;
      if (d.status === "queued") d.status = "canceled";
      else if (d.status === "active") dlCancel(path);
      const local = libraryLocalFor(d.id);
      for (const pl of PL.getPlaylists()) {
        PL.removeFromPlaylist(pl.id, path);
        if (local) PL.removeFromPlaylist(pl.id, local);
      }
      saveOnline(); renderPlaylists(); refreshView(); dlRender();
      flash(`Removed “${d.title}” from playlists`);
    }
  }));
}

function dlRetry() {
  for (const d of dlQueue) {
    if (d.permanent) continue; // final refusals (copyright/private/geo…) stay skipped
    if (d.status === "error" || d.status === "canceled") { d.status = "queued"; d.pct = 0; d.err = ""; d.tries = 0; }
  }
  dlRender();
  if (!dlRunning) dlPump();
}
// Force-retry the skipped/blocked tracks: clear them from the never-retry list
// and requeue. Useful after the download path itself was fixed.
function dlRetryBlocked() {
  let n = 0;
  for (const d of dlQueue) {
    if (d.status === "error" && d.permanent) {
      d.permanent = false; delete dlBlock[d.id];
      d.status = "queued"; d.pct = 0; d.err = ""; d.tries = 0; n++;
    }
  }
  if (n) { saveDlBlock(); flash(`Retrying ${n} blocked track${n === 1 ? "" : "s"}`); }
  dlRender();
  if (!dlRunning) dlPump();
}
async function downloadPlaylist(id) {
  const pl = PL.getPlaylists().find(p => p.id === id);
  if (!pl) return;
  const online = downloadablePaths(pl.paths);
  const dead = pl.paths.filter(p => isStreamTrack(p) && dlBlock[ytId(p)]).length;
  if (!online.length) {
    flash(dead
      ? `Nothing to download — ${dead} track${dead === 1 ? " is" : "s are"} unavailable at the source`
      : "All tracks of this playlist are already local");
    return;
  }
  // The advertised count is the one that will actually be attempted: promising
  // mp3s that are already present or already known gone wears out any trust in
  // the number shown.
  if (!await askConfirm(`Save “${pl.name}” locally?`, `${online.length} track${online.length === 1 ? "" : "s"} will be downloaded as mp3.${dead ? ` ${dead} already known unavailable ${dead === 1 ? "is" : "are"} skipped.` : ""}`, "Download")) return;
  const downloadDir = pl.downloadDir || await choosePlaylistDirectory(id, `Choose where “${pl.name}” stores mp3 files`);
  if (downloadDir) downloadTracks(online, false, downloadDir);
}
// A file for this video id already in the library (ANY source folder — the
// desktop script and the app share the "Title [id].ext" naming convention).
// Every candidate goes through the on-disk truth (_localOk): entries already
// probed-missing are skipped outright (fixes ghosts), unprobed ones are
// scheduled for the real filesystem check (probeLocal) so a stale library entry
// can't keep a track falsely "downloaded" forever. First credible candidate wins.
function libraryLocalFor(id) {
  if (!id) return null;
  if (!_localIdx.built) _rebuildLocalIdx();
  // No fallback scan: _rebuildLocalIdx indexes every [id] tag in the filename,
  // so an empty bucket genuinely means "no local file for this id".
  const cands = _localIdx.byId.get(id) || [];
  let cand = null, probed = false;
  for (const path of cands) {
    const st = _localOk.get(path);
    if (st === true) return path;                 // verified real file
    if (st === undefined) { cand ??= path; if (!probed) { probeLocal(path); probed = true; } }
    // st === null → currently probing; skip (don't report a probable ghost)
  }
  return cand;
}
function downloadTracks(paths, tryLocal = false, targetDir = "") {
  if (!IS_NATIVE) { flash("Downloads need the native app"); return; }
  let added = 0, blocked = 0;
  for (const p of paths) {
    if (!isOnline(p)) continue;
    if (dlQueue.some(d => d.path === p && (d.status === "queued" || d.status === "active"))) continue;
    // Don't trust libraryLocalFor here — it may return ghost paths for files
    // deleted from disk. The Rust backend's find_existing() does the real
    // filesystem check and will skip if already downloaded.
    if (dlBlock[ytId(p)]) { blocked++; continue; } // known-unavailable: never retried
    // Declined in the new-tracks prompt ("Not now"): silent batches leave them
    // alone until the user downloads one explicitly — downloadTracks is only
    // ever fired by a user action or the explicit accept in checkForNewTracks,
    // so reaching it is itself the explicit action that clears the memory.
    dlDeclined.delete(ytId(p));
    // Suppressed (its downloaded file was deleted on purpose) and nothing on
    // disk any more: downloading would resurrect exactly what the user erased.
    // tryLocal lets direct explicit attempts ("Download track locally") through.
    if (suppressedSet.has(ytId(p))) unsuppressNow(ytId(p));
    const t = onlineIndex.get(p);
    const references = PL.getPlaylists().filter(playlist => playlist.paths.some(path => ytId(path) === ytId(p))).length;
    const destination = references > 1 && S().sharedTracksDir ? S().sharedTracksDir : targetDir;
    dlQueue.push({ path: p, id: ytId(p), title: t?.title || p, thumbnail: t?.thumbnail || "", dir: destination || "", status: "queued", pct: 0 });
    added++;
  }
  const skipNote = blocked ? ` · ${blocked} unavailable skipped` : "";
  if (!added) { flash((blocked ? "Nothing to download" : "Already in the download queue") + skipNote); return; }
  if (blocked) flash(`Downloading ${added}${skipNote}`);
  dlRender();
  if (!dlRunning) dlPump();
}
let _dlErrShown = false;
// Bounded worker pool: up to S().dlConcurrency runners each pick the next
// "queued" item and drive it exactly like the old sequential pump did — same
// health check, same local-link shortcut, same storage cap, same transient
// retry/cooldown ladder, now shared across the whole pool instead of one
// track at a time. MAX_DL_WORKERS caps the pool at the highest selectable
// setting (4); each runner re-reads dlConcurrency before every pickup so a
// mid-batch change is honored (lazily) without restarting the batch.
const MAX_DL_WORKERS = 4;
async function dlPump() {
  if (dlRunning) return; // no-op if a pump is already driving the queue
  dlRunning = true;
  dlStopAll = false;
  _dlErrShown = false;

  // Health check before churning through the queue: if yt-dlp itself is
  // broken/missing, fail the whole batch at once with the real reason.
  // Skipped on Android — there's no yt-dlp there (the built-in engine downloads),
  // and the yt-dlp probe threw "no HOME directory", failing every download.
  try { if (!IS_ANDROID) await ytConfigPush(); }
  catch (e) {
    for (const d of dlQueue) if (d.status === "queued") { d.status = "error"; d.err = String(e); }
    dlRunning = false; dlRender();
    flash(`Downloads unavailable: ${e}`);
    return;
  }

  const touchedDirs = new Set();
  let ok = 0, reused = 0, cooldownIdx = 0, consecTransient = 0, capHit = false;
  dlNotice = "";
  // Storage cap: skip new downloads once the target folder passes the limit.
  const capMb = Math.max(0, Number(S().storageCapMb) || 0);
  // Pool-wide pause for the rate-limit cooldown ladder: while `cooling` is
  // true, no runner picks up a new item, but whatever is already in flight
  // is left to finish — exactly like the old single-track cooldown, just
  // scoped to every runner instead of the lone active download.
  let cooling = false;
  async function runCooldown() {
    if (cooling) return; // another runner is already driving this countdown
    cooling = true;
    const COOLDOWNS = [120, 300, 600, 1200];
    const wait = COOLDOWNS[Math.min(cooldownIdx, COOLDOWNS.length - 1)];
    cooldownIdx++;
    consecTransient = 0;
    for (let s = wait; s > 0 && !dlStopAll; s--) {
      dlNotice = `⏸ YouTube rate-limit — resuming in ${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
      dlRender();
      await sleep(1000);
    }
    dlNotice = "";
    dlRender();
    cooling = false;
  }

  async function runner() {
    for (;;) {
      if (dlStopAll) return;
      if (cooling) { await sleep(300); continue; }
      const limit = Math.max(1, Math.min(MAX_DL_WORKERS, Number(S().dlConcurrency) || 3));
      const activeNow = dlQueue.filter(x => x.status === "active").length;
      if (activeNow >= limit) { await sleep(300); continue; } // pool at its configured cap
      const d = dlQueue.find(x => x.status === "queued");
      if (!d) {
        if (activeNow === 0) return; // nothing left, nothing in flight: this runner is done
        await sleep(300); continue; // an in-flight item may still requeue on a transient error
      }
      // Claim it synchronously (no await above this line since the concurrency
      // check) so two runners can never grab the same queued item.
      d.status = "active"; d.pct = 0;
      // Smart pointer deduplication: if this YouTube id exists anywhere in the
      // library, verify it on disk and make every playlist reference that one
      // physical file. Never copy/download it again for another playlist folder.
      const shared = libraryLocalFor(d.id);
      if (shared && shared !== d.path) {
        const exists = await invoke("fs_exists", { path: shared }).catch(() => -1);
        if (exists === 1 || exists === true) {
          _localOk.set(shared, true);
          PL.replacePath(d.path, shared);
          d.status = "done"; d.pct = 100; d.reused = true; reused++;
          scheduleDlFlush(); dlRender();
          continue;
        }
      }
      // Enforce the storage cap before spending bandwidth on a new file.
      if (capMb && IS_NATIVE) {
        try {
          const dlDir = d.dir || S().downloadDir || (IS_ANDROID ? ANDROID_MUSIC_DIR + "/MusicPlayer" : "");
          if (dlDir) {
            const bytes = await invoke("folder_size", { path: dlDir });
            if (bytes >= capMb * 1024 * 1024) {
              capHit = true;
              d.status = "error"; d.permanent = true; d.err = "storage cap reached";
              for (const x of dlQueue) if (x.status === "queued") { x.status = "error"; x.permanent = true; x.err = "storage cap reached"; }
              dlRender();
              continue;
            }
          }
        } catch {}
      }
      if (dlStopAll) { d.status = "canceled"; dlRender(); continue; }
      dlRender();
      try {
        const file = await invoke("yt_download", { id: d.id, dir: d.dir || S().downloadDir || "", quality: S().downloadQuality || "best" });
        d.status = "done"; d.pct = 100; ok++; cooldownIdx = 0; consecTransient = 0;
        // An explicit fresh download settles both memories: the "deleted on
        // purpose" suppression lifts and the track is never proposed again.
        if (d.id && suppressedSet.delete(d.id)) saveSuppressed();
        if (d.id && dlDeclined.delete(d.id)) saveDeclined();
        const dir = dirOf(file);
        if (dir) touchedDirs.add(dir);
        // The download destination is a source too. Persist it immediately so
        // it stays selectable even while temporarily empty later.
        if (dir && !folders.includes(dir)) folders.push(dir);
        PL.replacePath(d.path, file); // playlists now point at the local file
        const meta = onlineIndex.get(d.path) || {};
        if (!library.some(x => x.path === file)) {
          library.push({
            path: file,
            title: d.title || meta.title || baseName(file),
            artist: meta.artist || "Unknown Artist",
            album: meta.album || "YouTube Downloads",
            duration_secs: meta.duration_secs || d.duration_secs || 0,
            gain: 1,
            thumbnail: meta.thumbnail || d.thumbnail || ""
          });
        }
        // Coalesced: this used to run per FINISHED TRACK, inside a pool of up to
        // 4 concurrent downloads. saveLibrary dedupes the whole library and
        // stringifies megabytes, renderPlaylists is O(playlists × library) and
        // refreshView redraws everything — so a 200-track batch spent minutes
        // with the UI frozen, exactly while the user is most likely scrolling.
        // The in-memory state above (library.push / PL.replacePath) is already
        // correct and synchronous; only the persist + redraw is deferred.
        scheduleDlFlush();
      } catch (e) {
        const msg = String(e);
        if (msg.includes("canceled") || dlStopAll) { d.status = "canceled"; }
        else if (dlTransientErr(msg)) {
          // Rate-limit-style refusal or network blip: never abandon the track —
          // requeue it at the BACK so one stubborn video doesn't block the
          // batch, and retry it later.
          d.tries = (d.tries || 0) + 1;
          consecTransient++;
          console.warn("[download transient]", d.id, `try ${d.tries}`, msg);
          if (d.tries >= 4) { d.status = "error"; d.err = `${msg} (after ${d.tries} tries)`; }
          else {
            d.status = "queued"; d.err = msg;
            const at = dlQueue.indexOf(d);
            if (at >= 0) { dlQueue.splice(at, 1); dlQueue.push(d); }
          }
        } else {
          // Final refusal (copyright claim, private/deleted, geo/age/premium…):
          // mark it, remember it forever, move on — no retry, no cooldown.
          d.status = "error"; d.permanent = true; d.err = msg;
          dlBlock[d.id] = msg; saveDlBlock();
          if (S().autoAlternativeSources && !d.altTried) { d.altTried = true; void findAlternativeSource(d.path, { download: true }); }
          console.error("[download final]", d.id, msg);
          // Surface the reason once (permission / storage errors are otherwise
          // buried in the downloads panel — the #1 "downloads don't work" cause).
          if (!_dlErrShown) { _dlErrShown = true; flash(`Download failed: ${msg.slice(0, 120)}`); }
        }
      }
      dlRender();
      if (dlStopAll) return;

      if (consecTransient >= 3) {
        // Three transient refusals in a row across the pool = real rate limit.
        // Pause every runner (progressively longer, capped at 20 min, repeated
        // as needed) — after any success the ladder resets to short waits.
        await runCooldown();
      } else if (dlQueue.some(x => x.status === "queued")) {
        // Polite pacing between tracks (the script sleeps 2-5s for the same reason).
        await sleep(1200 + Math.random() * 1800);
      }
    }
  }

  // Always spawn the max pool size; each runner's own concurrency check
  // (re-read every pickup) is what actually throttles active downloads to
  // S().dlConcurrency, so raising/lowering the setting mid-batch takes
  // effect at the next pickup instead of waiting for a fresh dlPump() call.
  await Promise.all(Array.from({ length: MAX_DL_WORKERS }, runner));

  for (const dir of touchedDirs) {
    // No silent sources: downloading to a folder should never push it onto the
    // Sources list on its own. The rescan is required (otherwise the song has
    // no tags in the library), but the setting belongs in the sidebar.
    await rescanFolder(dir); // picks up the new files with proper tags
  }
  await saveOnline();

  // Re-link BEFORE redrawing. Every successful download already does its own
  // PL.replacePath, but a file may only enter the library at the rescan above —
  // the playlist then keeps its `yt:` path, the track still counts as not
  // downloaded, and vanishes from the filtered view just as it landed on disk.
  // That was the cause of "only the tracks from before the download show up".

  // Settle anything scheduleDlFlush() still owes before reading the library.
  await flushDlNow();

  let relinked = 0;
  for (const d of dlQueue) {
    if (d.status !== "done" || !d.id || !d.path) continue;
    const local = libraryLocalFor(d.id);
    if (local && local !== d.path) { PL.replacePath(d.path, local); relinked++; }
  }
  if (relinked) {
    await Promise.all([
      saveLibrary({ strict: true }),
      PL.persist({ strict: true }),
    ]);
  }

  renderPlaylists(); refreshView();
  dlRunning = false;
  dlRender();
  if (capHit) flash(`Storage cap reached (${capMb} MB) — remaining downloads skipped`);
  else if (ok || reused) flash(`${ok} downloaded${reused ? ` · ${reused} shared file${reused === 1 ? "" : "s"} reused` : ""}`);

  await offerPurgeUnavailable();
}

// A final refusal from the source (removed, private, blocked) almost always
// means the track is not playable AT ALL any more, not even online: keeping it
// in a playlist leaves only a dead row that fails on every play. So removal is
// offered — never done on its own, the video may come back and it is the
// user's call.
async function offerPurgeUnavailable() {
  const dead = dlQueue.filter(d => d.permanent && d.id);
  if (!dead.length) return;

  const paths = new Set();
  for (const d of dead) {
    paths.add("yt:" + d.id);
    if (d.path) paths.add(d.path);
  }
  // Nothing to remove if those tracks turn out to have a local file.
  const removable = [...paths].filter(p => isStreamTrack(p));
  if (!removable.length) return;

  const titles = dead.slice(0, 5).map(d => `• ${d.title || d.id}`).join("\n");
  const more = dead.length > 5 ? `\n… and ${dead.length - 5} more` : "";
  const okToPurge = await askConfirm(
    `${dead.length} track${dead.length === 1 ? "" : "s"} unavailable at the source`,
    `${titles}${more}\n\nThese cannot be downloaded and cannot be streamed either. Remove them from your playlists and library?`,
    "Remove"
  );
  if (!okToPurge) return;

  const rm = new Set(removable);
  for (const pl of PL.getPlaylists()) pl.paths = pl.paths.filter(p => !rm.has(p));
  PL.persist();
  library = library.filter(t => !rm.has(t.path));
  await saveLibrary();

  // The queue is purged too: otherwise the same question would come back on the
  // next batch for tracks that are nowhere any more.
  for (let i = dlQueue.length - 1; i >= 0; i--) if (dlQueue[i].permanent) dlQueue.splice(i, 1);
  saveDlQueue();
  renderPlaylists(); refreshView(); dlRender();
  flash(`${rm.size} unavailable track${rm.size === 1 ? "" : "s"} removed`);
}

// Your Library means everything you have, not everything you downloaded. Online
// tracks sitting in playlists are adopted into the library so they show up here
// without ever being saved as mp3. Adoption is one-way on purpose: dropping a
// track from a playlist should not make it disappear from your library.
// Cheap when there is nothing new, so it can run on every open and self-heal
// after imports, follows and playlist edits without hooking each of them.
function adoptPlaylistOnline() {
  const have = new Set(library.map(t => t.path));
  const add = [];
  for (const pl of PL.getPlaylists()) {
    for (const p of pl.paths) {
      if (!isOnline(p) || have.has(p)) continue;
      if (suppressedSet.has(ytId(p))) continue; // deleted on purpose — never re-add
      const t = ensureOnlineTrack(p);
      if (!t) continue;
      have.add(p);
      add.push(t);
    }
  }
  if (!add.length) return 0;
  library = library.concat(add);
  return add.length;
}

async function refreshActiveViewAction() {
  const btns = document.querySelectorAll("#libRefreshBtn, #plRefreshBtn");
  btns.forEach(b => b.classList.add("spinning"));
  flash("Refreshing titles, icons & covers…");
  try {
    for (const d of dlQueue) {
      if (d.status === "done" && d.id) {
        const local = libraryLocalFor(d.id);
        if (local && d.path) {
          PL.replacePath(d.path, local);
        }
      }
    }
    if (active.type === "library") {
      enrichLibrary();
      await loadOnline();
      saveLibrary();
      showLibrary();
    } else if (active.type === "playlist") {
      await loadOnline();
      // Re-fetches titles from the SOURCE when the playlist has one. Without it
      // "Refresh" only reread the local cache: a video renamed upstream, or
      // imported before its metadata was known, kept its "YouTube Track
      // (dQw4w9WgXcQ)" label forever.
      const pl = PL.getPlaylists().find(p => p.id === active.id);
      if (pl?.sourceUrl && IS_NATIVE) {
        try {
          const res = await invoke("yt_playlist", { url: pl.sourceUrl });
          let renamed = 0;
          for (const r of res.tracks || []) {
            const t = onlineFromResult(r);
            const prev = onlineIndex.get(t.path);
            if (prev && prev.title === t.title && prev.artist === t.artist) continue;
            onlineIndex.set(t.path, t);
            // The downloaded file carries the same videoId: its tags are
            // refreshed too, or the local copy keeps the stale label.
            const local = libraryLocalFor(ytId(t.path));
            if (local) {
              const lt = library.find(x => x.path === local);
              if (lt) { lt.title = t.title; lt.artist = t.artist; }
            }
            renamed++;
          }
          if (renamed) { await saveOnline(); await saveLibrary(); }
        } catch (e) { console.warn("[refresh playlist]", e); }
      }
      adoptPlaylistOnline();
      openPlaylist(active.id);
    } else if (active.type === "source") {
      rescanFolder(active.id);
    } else {
      refreshView();
    }
    flash("Refreshed titles, icons & covers");
  } catch (e) {
    console.error("[refresh]", e);
    refreshView();
    flash("Refreshed view");
  } finally {
    btns.forEach(b => b.classList.remove("spinning"));
  }
}

function showLibrary() {
  active = { type: "library", id: "" };
  markActive();
  selected.clear();
  if (adoptPlaylistOnline()) saveLibrary();
  const artists = new Set(library.map(t => t.artist)).size;
  const libPaths = library.map(t => t.path);
  const nOnline = libPaths.filter(isOnline).length;
  const nDl = downloadablePaths(libPaths).length;
  const nDead = libPaths.filter(p => isStreamTrack(p) && dlBlock[ytId(p)]).length;
  const libraryActions = buildLibraryActions({ downloadableCount: nDl });
  // The library behaves like a playlist you cannot delete: same header, same
  // actions, same drag-to-reorder. "Follow" is deliberately absent — following
  // mirrors an upstream playlist, and the library has no upstream to mirror.
  setViewHead({
    icon: IC.disc,
    title: "Your Library",
    subtitle: `${library.length} songs · ${artists} artist${artists === 1 ? "" : "s"} · ${folders.length} folder${folders.length === 1 ? "" : "s"}${nOnline ? ` · ${nOnline} online` : ""}${nDead ? ` · ${nDead} unavailable` : ""}`,
    // Always show every action: controls that vanish when their count reaches
    // zero read as missing, while a stable row can explain that there is nothing
    // to do. Button labels collapse automatically in icon-only mode.
    actions: renderLibraryActions(libraryActions, icon => ic(IC[icon]), esc),
  });
  bindLibraryActions($, libraryActions, {
    refresh: refreshActiveViewAction,
    addUrl: addUrlToLibrary,
    download: downloadLibraryOnline,
    cleanDuplicates: () => checkDuplicatesFlow("library"),
    deleteBlocked: deleteBlockedTracks,
  }, runCleanup);
  $("#recoRail")?.remove();
  renderTracks(library);
}

// ─── "For you" rail on the library home ───
// YouTube has no public "personalized feed" endpoint an external app can call,
// so we do the honest version: seed yt-dlp searches with YOUR recent listening
// (titles + artists of the last tracks played / most played) — with your
// browser cookies attached, so the results rank the way YouTube ranks for you.
// Rendered as a horizontal card rail pinned above the track list. Fails silent
// (no rail) when there's nothing to seed from or the network is down.
let _recoState = { day: "", loaded: false, tracks: [] };
// Recommendation seeds: last 3 distinct "artist title" from history, falling
// back to your top-played tracks (so a fresh install still gets a rail/feed).
function recoSeeds() {
  const seeds = [];
  for (const h of history2) {
    const t = trackByPath(h.path) || h;
    const s = `${t.artist} ${t.title}`.trim();
    if (s && !seeds.includes(s)) seeds.push(s);
    if (seeds.length >= 3) break;
  }
  return seeds.length ? seeds : statsAggWorldwide();
}
async function renderRecoRail() {
  $("#recoRail")?.remove();
}
// Top played as recommendation seeds when history is empty.
function statsAggWorldwide() {
  const s = statsAgg();
  return [...s.rows].sort((a, b) => b.n - a.n).slice(0, 3).map(r => `${r.artist || ""} ${r.title || ""}`.trim()).filter(Boolean);
}
function _paintReco(tracks) {
  const listHost = $("#trackList");
  if (!listHost || !tracks?.length) return;
  $("#recoRail")?.remove();

  // Inject fallback styles for recommendation rail if stylesheet missing or stale
  if (!document.getElementById("recoFallbackStyles")) {
    const st = document.createElement("style");
    st.id = "recoFallbackStyles";
    st.textContent = `
      .reco-rail { margin: 10px 0 18px 0; padding: 14px 16px; background: rgba(255,255,255,0.03); border: 1px solid rgba(255,255,255,0.07); border-radius: 12px; box-sizing: border-box; }
      .reco-head { display: flex; align-items: center; gap: 8px; margin-bottom: 12px; }
      .reco-title { display: inline-flex; align-items: center; gap: 6px; font-weight: 700; font-size: 14px; color: var(--tx, #fff); }
      .reco-sub { font-size: 12px; color: var(--t2, #a0a0b0); margin-left: 4px; }
      .reco-refresh { margin-left: auto; }
      .reco-row { display: flex; gap: 12px; overflow-x: auto; padding-bottom: 4px; scrollbar-width: thin; }
      .reco-card { flex: 0 0 135px; width: 135px; background: rgba(255,255,255,0.04); border: 1px solid rgba(255,255,255,0.06); border-radius: 8px; padding: 8px; cursor: pointer; transition: transform 0.15s ease, background 0.15s ease; box-sizing: border-box; }
      .reco-card:hover { background: rgba(255,255,255,0.09); transform: translateY(-2px); }
      .reco-thumb { width: 100%; height: 115px; border-radius: 6px; background-size: cover; background-position: center; background-color: rgba(255,255,255,0.05); margin-bottom: 6px; }
      .reco-t { font-weight: 600; font-size: 12px; color: var(--tx, #fff); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-bottom: 2px; }
      .reco-a { font-size: 11px; color: var(--t2, #a0a0b0); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
    `;
    document.head.appendChild(st);
  }

  const rail = document.createElement("div");
  rail.id = "recoRail";
  rail.className = "reco-rail";
  rail.innerHTML = `<div class="reco-head"><span class="reco-title">${IC.sparkle} For you</span><span class="reco-sub">from your listening</span>
    <button class="btn-line sm reco-refresh" title="Refresh recommendations">${ic(IC.refresh)} Refresh</button></div>
    <div class="reco-row">` + tracks.slice(0, 20).map((t, i) => `
      <div class="reco-card" data-ri="${i}" title="${esc(t.title)}">
        <div class="reco-thumb"${t.thumbnail ? ` style="background-image:url('${esc(t.thumbnail)}')"` : ""}></div>
        <div class="reco-t">${esc(t.title)}</div>
        <div class="reco-a">${esc(t.artist)}</div>
      </div>`).join("") + `</div>`;
  listHost.parentElement.insertBefore(rail, listHost);
  // Remote thumbnails must go through the Rust proxy like every other cover:
  // network background-images do not paint on the engines this app runs on, so
  // without this the cards stay blank even once they are styled.
  proxyCovers(rail);
  rail.querySelector(".reco-refresh")?.addEventListener("click", () => { _recoState.loaded = false; renderRecoRail(); });
  rail.querySelectorAll(".reco-card").forEach(el => el.addEventListener("click", async () => {
    const t = tracks[Number(el.dataset.ri)];
    if (!t) return;
    onlineIndex.set(t.path || `yt:${t.id}`, t);
    queue = [t.path || `yt:${t.id}`];
    history = [];
    await hardPlay(0);
  }));
}

// ─── YouTube home feed view ───
// A dedicated tab ("YouTube" in the top nav) showing a few horizontal card
// sections below one another: For you (recommendations seeded from listening),
// Trending, From current track, and a local History replay. Online sections
// render a skeleton first and fill in lazily; each is cached per day and has a
// Refresh button. All cards reuse the .track.yt-card markup so the existing
// play / select / context-menu delegation works untouched — `view` is the
// concatenation of every track on screen.
const _feedState = { day: "", forYou: null, trending: null, current: null };
// What each section CURRENTLY has on screen, keyed by section id. Kept apart
// from _feedState on purpose: _feedState is the per-day cache of the ONLINE
// sections only, so a local section (History, rebuilt on every render and never
// cached) had no entry there and _reindexFeed skipped it — its cards kept the
// placeholder data-idx/data-more="0" and every ⋮ / ▶ on a History card resolved
// to view[0], i.e. the first "For you" recommendation. Downloading from that
// menu then queued a recommendation nobody asked for.
const _feedShown = Object.create(null);
function ytFeedSections() {
  const want = String(S().ytFeedSections || "forYou,trending,current,history").split(",").map(s => s.trim()).filter(Boolean);
  const all = [
    { id: "forYou", title: "For you", icon: IC.search, local: false },
    { id: "trending", title: "Trending", icon: IC.chart, local: false },
    { id: "current", title: "From current track", icon: IC.headphones, local: false },
    { id: "history", title: "History", icon: IC.clock, local: true },
  ];
  return all.filter(d => want.includes(d.id));
}
async function _feedData(sec) {
  const lim = Math.max(1, Math.min(50, Number(S().ytFeedLimit) || 12));
  if (sec.id === "forYou") {
    return invoke("yt_recommendations", { seeds: recoSeeds() }).then(rs => (rs || []).map(onlineFromResult));
  }
  if (sec.id === "trending") {
    return invoke("yt_trending", { limit: lim, region: S().ytFeedRegion || null }).then(rs => (rs || []).map(onlineFromResult));
  }
  if (sec.id === "current") {
    const t = curIndex >= 0 ? trackByPath(effectivePath(queue[curIndex]) || queue[curIndex]) : null;
    const seed = t ? `${t.artist} ${t.title}`.trim() : "";
    if (!seed) return null; // hide the section: no current track to seed from
    return invoke("yt_recommendations", { seeds: [seed] }).then(rs => (rs || []).map(onlineFromResult));
  }
  if (sec.id === "history") {
    return history2.slice(0, lim).map(h => trackByPath(h.path) || h).filter(Boolean);
  }
  return [];
}
function _feedCard(t, i) {
  const vs = fmtViews(t.views);
  return `<div class="track yt-card ${curIndex >= 0 && queue[curIndex] === t.path ? "playing" : ""}" data-path="${esc(t.path)}" data-idx="${i}">
    <div class="yc-thumb"${t.thumbnail ? ` style="background-image:url('${esc(t.thumbnail)}')"` : ""}>
      <span class="yc-dur">${fmtDur(t.duration_secs)}</span>
      <button class="yc-play" data-play="${i}" title="Play now">${IC.play}</button>
    </div>
    <div class="yc-meta">
      <div class="yc-title" title="${esc(t.title)}">${esc(t.title)}</div>
      <div class="yc-sub">${esc(t.artist)}${vs ? ` · ${vs}` : ""}</div>
    </div>
    <button class="more yc-more" title="More" data-more="${i}">${IC.dots}</button>
  </div>`;
}
function _skeleton(sec) {
  return Array.from({ length: 6 }, () =>
    `<div class="track yt-card fs-skel"><div class="yc-thumb fs-skel-t"></div><div class="yc-meta"><div class="fs-skel-l"></div><div class="fs-skel-l short"></div></div></div>`).join("");
}
function showYtFeed() {
  active = { type: "ytfeed", id: "" };
  // Same trap as showStats: this view rewrites #trackList directly, so a stale
  // _virt from a virtualized list view makes the persistent scroll listener
  // re-slice the feed markup and wipe it on the first scroll tick.
  _virt = null;
  markActive();
  selected.clear();
  setViewHead({ icon: IC.globe, title: "YouTube", subtitle: "Your personal feed", actions: "" });
  const host = $("#trackList");
  showListChrome(false);
  host.classList.add("yt-grid");
  const secs = ytFeedSections();
  const today = new Date().toISOString().slice(0, 10);
  if (_feedState.day !== today) { _feedState.day = today; _feedState.forYou = _feedState.trending = _feedState.current = null; }
  view = [];
  for (const k of Object.keys(_feedShown)) delete _feedShown[k]; // nothing is on screen yet
  host.innerHTML = secs.length
    ? secs.map(sec => `<div class="feed-section" data-sec="${sec.id}">
        <div class="list-sep"><span class="fs-title">${sec.icon} ${esc(sec.title)}</span><span class="fs-sub" data-sec-sub></span><button class="btn-line sm feed-refresh" data-sec-refresh="${sec.id}" title="Refresh this section">${ic(IC.refresh)} Refresh</button></div>
        <div class="feed-cards" data-sec-cards="${sec.id}">${sec.local ? "" : _skeleton(sec)}</div>
      </div>`).join("")
    : `<div class="empty"><div class="empty-ico">${IC.globe}</div>All feed sections are disabled in Settings → YouTube.</div>`;
  host.querySelectorAll("[data-sec-refresh]").forEach(btn => btn.addEventListener("click", () => { _feedState[btn.dataset.secRefresh] = null; showYtFeed(); }));
  secs.forEach(sec => _renderFeedSection(sec, host));
  proxyCovers(host);
  fixThumbHeights(host);
}
async function _renderFeedSection(sec, host) {
  const cardsEl = host.querySelector(`[data-sec-cards="${sec.id}"]`);
  if (!cardsEl) return;
  // Online sections render a skeleton first; the local History one fills instantly.
  if (!sec.local && _feedState[sec.id] == null) cardsEl.innerHTML = _skeleton(sec);
  let tracks = _feedState[sec.id];
  if (tracks == null) {
    try { tracks = await _feedData(sec); }
    catch (e) { diagnostics.record("debug", "feed", `${sec.id}_unavailable`, String(e).slice(0, 500)); tracks = null; }
    if (active.type !== "ytfeed") return; // user navigated away mid-fetch
    if (sec.id in _feedState) _feedState[sec.id] = tracks;
  }
  const section = host.querySelector(`[data-sec="${sec.id}"]`);
  if (!tracks || !tracks.length) { delete _feedShown[sec.id]; if (section) section.remove(); _reindexFeed(host); return; }
  cardsEl.innerHTML = tracks.map(t => _feedCard(t, 0)).join(""); // idx rewritten by _reindexFeed
  _feedShown[sec.id] = tracks; // must be set BEFORE _reindexFeed, cached or not
  section.querySelector("[data-sec-sub]").textContent = `${tracks.length} track${tracks.length === 1 ? "" : "s"}`;
  _reindexFeed(host);
  proxyCovers(cardsEl);
  fixThumbHeights(cardsEl);
}
// `view` is the concatenation of every rendered section's tracks, in display
// order, deduped on path. After any section (re)fills, realign every card's
// data-idx / data-play / data-more so the existing delegation resolves the
// right track. local track objects stay untouched in the library/onlineIndex.
function _reindexFeed(host) {
  view = [];
  for (const s of ytFeedSections()) {
    const cur = _feedShown[s.id];
    const el = host.querySelector(`[data-sec-cards="${s.id}"]`);
    if (!el || !Array.isArray(cur)) continue;
    const cards = el.querySelectorAll(".yt-card");
    cur.forEach((t, ci) => {
      let i = view.findIndex(x => x.path === t.path);
      if (i < 0) { i = view.length; view.push(t); }
      const c = cards[ci];
      if (c) { c.dataset.idx = i; c.querySelector("[data-play]")?.setAttribute("data-play", i); c.querySelector("[data-more]")?.setAttribute("data-more", i); }
    });
  }
}

// Music import accepts exactly one video. Playlist import has its own hot-bar flow.
async function addUrlToLibrary() {
  if (!IS_NATIVE) { flash("Adding by URL needs the native app"); return; }
  const url = await askText("Import one video", { placeholder: "YouTube video URL", ok: "Import video" });
  if (!url) return;
  flash("Fetching…");
  try {
    const videoUrl = normalizeSingleVideoUrl(url);
    const res = await invoke("yt_playlist", { url: videoUrl });
    const tracks = [onlineFromResult(singleTrackFromResult(res))];
    tracks.forEach(t => onlineIndex.set(t.path, t));
    const have = new Set(library.map(t => t.path));
    const keys = new Set(library.map(trackKey).filter(Boolean));
    // Dedupe by musical identity too — a track already local (downloaded mp3)
    // must NOT be re-added as a separate yt: row or the UI shows the song twice.
    const fresh = tracks.filter(t => !have.has(t.path) && !keys.has(trackKey(t)));
    library = library.concat(fresh);
    if (S().autoLyrics) for (const t of fresh) queueLyricsLookup(t, t.path);
    saveOnline();
    await saveLibrary();
    if (active.type === "library") showLibrary();
    flash(fresh.length ? `Added ${fresh.length} track${fresh.length === 1 ? "" : "s"}` : "Already in your library");
    if (fresh.length) await offerDownloadNew(fresh.map(t => t.path), "library");
  } catch (e) { flash(`Could not add: ${e}`); }
}

async function downloadLibraryOnline() {
  const all = library.map(t => t.path);
  const online = downloadablePaths(all);
  const dead = all.filter(p => isStreamTrack(p) && dlBlock[ytId(p)]).length;
  if (!online.length) {
    flash(dead
      ? `Nothing to download — ${dead} track${dead === 1 ? " is" : "s are"} unavailable at the source`
      : "Everything in your library is already local");
    return;
  }
  if (!await askConfirm("Save these locally?", `${online.length} track${online.length === 1 ? "" : "s"} will be downloaded as mp3.${dead ? ` ${dead} already known unavailable ${dead === 1 ? "is" : "are"} skipped.` : ""}`, "Download")) return;
  downloadTracks(online);
}

// ─── Duplicate Checker ───
function findDuplicates(tracks) {
  // Group by canonical musical identity (trackKey) — not by path — so a
  // song stored both as "yt:<id>" and as a local mp3 (with or without [id])
  // lands in ONE group even when raw paths differ. trackKey already strips
  // decorative suffixes and tolerates ±2s on duration.
  const byKey = new Map();
  for (const t of tracks) {
    if (!t || !t.path) continue;
    const k = trackKey(t) || ("path:" + t.path); // unkeyable → its own group, by path
    if (!byKey.has(k)) byKey.set(k, []);
    byKey.get(k).push(t);
  }

  const dupGroups = [];
  for (const [k, group] of byKey.entries()) {
    if (group.length < 2) continue;
    const allInGroup = [...group];
    allInGroup.sort((a, b) => trackRichness(b) - trackRichness(a)); // local + rich metadata first
    const keep = allInGroup[0];
    const dups = allInGroup.slice(1);
    const isYt = k.startsWith("yt:");
    dupGroups.push({
      keep, duplicates: dups, allTracks: allInGroup,
      reason: isYt ? `Same YouTube ID (${k.slice(3)})` : (k.startsWith("path:") ? "Identical path" : "Same song (title · artist · duration)"),
    });
  }
  return dupGroups;
}

function openDupModal({ groups, totalDups, scopeName, onConfirm }) {
  const modal = $("#dupModal");
  if (!modal) return;
  $("#dupTitle").textContent = "Clean Duplicates";
  $("#dupSummary").innerHTML = `Found <b>${totalDups}</b> duplicate song${totalDups === 1 ? "" : "s"} in this ${scopeName}.`;

  const listEl = $("#dupList");
  listEl.innerHTML = groups.map(g => `
    <div style="margin-bottom:8px; padding-bottom:6px; border-bottom:1px solid var(--border, rgba(255,255,255,0.1));">
      <div style="font-weight:600; color:var(--fg, #fff);">${esc(g.keep.title)} <span style="font-weight:normal; opacity:0.7;">— ${esc(g.keep.artist)}</span></div>
      <div style="font-size:11px; color:#4ade80; margin-top:2px;">${IC.check} Keeping: ${isStreamTrack(g.keep) ? "Online stream" : esc(baseName(localFileFor(g.keep.path) || g.keep.path))}</div>
      ${g.duplicates.map(d => `
        <div style="font-size:11px; color:#f87171; margin-top:2px;">${IC.slash} Removing: ${isStreamTrack(d) ? "Online stream" : esc(baseName(localFileFor(d.path) || d.path))}</div>
      `).join("")}
    </div>
  `).join("");

  $("#dupDelFiles").checked = false;
  $("#dupConfirm").textContent = `Remove ${totalDups} Duplicate${totalDups === 1 ? "" : "s"}`;
  modal.hidden = false;

  const close = () => { modal.hidden = true; };
  $("#dupClose").onclick = close;
  $("#dupCancel").onclick = close;
  $("#dupConfirm").onclick = () => {
    close();
    onConfirm($("#dupDelFiles").checked);
  };
}

async function checkDuplicatesFlow(type, plId = "") {
  let tracks = [];
  if (type === "playlist") {
    const pl = PL.getPlaylists().find(p => p.id === plId);
    if (!pl) return;
    const by = new Map(library.map(t => [t.path, t]));
    tracks = pl.paths.map(p => by.get(p) || ensureOnlineTrack(p)).filter(Boolean);
  } else {
    tracks = library;
  }

  const groups = findDuplicates(tracks);
  if (!groups.length) {
    flash("No duplicate songs found");
    return;
  }

  const totalDups = groups.reduce((acc, g) => acc + g.duplicates.length, 0);

  openDupModal({
    groups,
    totalDups,
    scopeName: type === "playlist" ? "playlist" : "library",
    onConfirm: async (delDiskFiles) => {
      const dupPaths = new Set();
      groups.forEach(g => g.duplicates.forEach(d => dupPaths.add(d.path)));

      if (type === "playlist") {
        const pl = PL.getPlaylists().find(p => p.id === plId);
        if (pl) {
          pl.paths = pl.paths.filter(p => !dupPaths.has(p));
          // playlists.js exports `persist`, not `_persist` (module-private).
          // L'ancien `PL._persist?.()` visait un undefined et l'optional
          // chaining swallowed the call silently: the playlist was cleaned in
          // memory but never written, so duplicates came back on restart. No
          // optional chaining here — if the function ever disappears, this must
          // break loudly rather than go quiet.
          PL.persist();
        }
      } else {
        library = library.filter(t => !dupPaths.has(t.path));
        await saveLibrary();
      }

      if (delDiskFiles) {
        const filesToDelete = [];
        for (const g of groups) {
          const localFiles = [...new Set(g.allTracks.map(t => localFileFor(t.path)).filter(p => p && !isOnline(p)))];
          if (localFiles.length >= 2) {
            filesToDelete.push(...localFiles.slice(1));
          }
        }
        if (filesToDelete.length > 0) {
          await deleteLocalFiles(filesToDelete);
        }
      }

      saveOnline();
      renderPlaylists();
      refreshView();
      flash(`Removed ${totalDups} duplicate song${totalDups === 1 ? "" : "s"}`);
    }
  });
}
function markActive() {
  $("#navLibrary").classList.toggle("active", active.type === "library");
  $("#navHistory").classList.toggle("active", active.type === "history");
  $("#navStats").classList.toggle("active", active.type === "stats");
  $("#navYtFeed")?.classList.toggle("active", active.type === "ytfeed");
  syncNavSourcesActive();
  renderSources();
  // playlist highlight is refreshed by renderPlaylists on open; refresh to sync
  document.querySelectorAll("#playlistsList .pl-row[data-pl]").forEach(el => el.classList.toggle("active", active.type === "playlist" && active.id === el.dataset.pl));
}

// ─── Playback (gapless) ───
// Shuffle = a pre-computed permutation of the queue (like real players), so
// the upcoming order is stable, visible in "Up next", and never repeats a
// track until the whole queue has played.
let shufOrder = [];
let shufQueueSignature = "";
function buildShuffle(startIdx) {
  shufQueueSignature = shuffleSignature(queue);
  shufOrder = buildShuffleOrder(queue.length, startIdx);
}
function playOrder() {
  if (!shuffle) return queue.map((_, i) => i);
  if (shufOrder.length !== queue.length ||
      shuffleSignature(queue) !== shufQueueSignature ||
      (curIndex >= 0 && !shufOrder.includes(curIndex))) buildShuffle(curIndex);
  return shufOrder;
}
// Queue indexes that will play after the current track (repeat-aware).
function upcomingIndexes(max = 25) {
  const out = [];
  if (curIndex < 0 || !queue.length || repeatMode === "one") return out;
  const order = playOrder();
  const pos = order.indexOf(curIndex);
  for (let k = 1; k < order.length && out.length < max; k++) {
    const at = pos + k;
    if (at < order.length) out.push(order[at]);
    else if (repeatMode === "all") out.push(order[at - order.length]);
    else break;
  }
  return out;
}
// `manual` = user pressed Next: skips repeat-one and still wraps on repeat-all.
function nextIndex(from, manual = false) {
  if (!queue.length) return -1;
  if (repeatMode === "one" && !manual) return from;
  const order = playOrder();
  const pos = order.indexOf(from);
  // Walk forward skipping blocked tracks (they can't be played until unblocked).
  for (let step = pos + 1; step < order.length; step++) {
    if (!isBlocked(queue[order[step]])) return order[step];
  }
  if (repeatMode !== "off") {
    for (const idx of order) { if (idx !== from && !isBlocked(queue[idx])) return idx; }
  }
  return continueFromLibrary();
}
// Library songs added after the list (see continueFromLibrary).
const _libraryContinued = new Set();
// Turning the option off takes back the library song queued ahead of time.
function dropQueuedContinuation() {
  let dropped = false;
  while (queue.length - 1 > curIndex && _libraryContinued.has(queue[queue.length - 1])) {
    _libraryContinued.delete(queue.pop());
    dropped = true;
  }
  if (dropped && shuffle) {
    shufOrder = shufOrder.filter(index => index < queue.length);
    shufQueueSignature = shuffleSignature(queue);
  }
  return dropped;
}
// Settings → "Keep playing from your library": once the list has nothing left to
// play (repeat off), ONE library song is added after it, then the next one when
// that one is reached, and so on. Shuffle picks them at random; without it they
// come in library order. A list played from the library itself has none left.
function continueFromLibrary() {
  if (!S().continueWithLibrary || repeatMode !== "off" || !library.length) return -1;
  // A song can sit in the queue as a stream and in the library as its download:
  // both spellings, and the video id, count as already queued.
  const queued = new Set(queue.flatMap(p => [p, effectivePath(p)]));
  const queuedIds = new Set(queue.map(videoIdOf).filter(Boolean));
  const fresh = library.filter(t => !queued.has(t.path)
    && !queuedIds.has(videoIdOf(t.path))
    && !isBlocked(t.path) && !(isStreamTrack(t.path) && dlBlock[ytId(t.path)]));
  if (!fresh.length) return -1;
  // Library order only matters without shuffle.
  const candidates = shuffle ? fresh : sortTracks(fresh);
  const path = pickLibraryContinuation(candidates.map(t => t.path), queue, { shuffle });
  if (!path) return -1;
  _libraryContinued.add(path);
  const order = playOrder(); // settle the current order before it grows
  queue.push(path);
  const index = queue.length - 1;
  if (shuffle) {
    // Extend the shuffled order instead of rebuilding it, which would bring back
    // songs that have already played.
    shufOrder = [...order, index];
    shufQueueSignature = shuffleSignature(queue);
  }
  return index;
}
function updateNowPlaying(t, path) {
  const artworkToken = _playbackArtworkGate.select(path || t?.path || "");
  setPlayIcon(true);
  // innerHTML rather than textContent: the title carries the storage badge, so
  // you can tell at a glance whether what is playing needs the network.
  $("#nowTitle").innerHTML = t
    ? `${esc(t.title)}${netBadge(path || t.path)}`
    : esc(baseName(path || ""));
  $("#nowSub").textContent = t ? `${t.artist} — ${t.album}` : "";
  const art = $("#npArt");
  if (t) {
    setArtPlaceholder(art, t, artworkToken);
    if (S().showArt) {
      if (t.thumbnail) setArtImg(art, t.thumbnail, artworkToken);
      else {
        const cov = coverCache.get(albumKey(t));
        if (cov) setArtImg(art, cov);
        else { setCurrentArtwork("", artworkToken); fetchCover(t); }
      }
    } else setCurrentArtwork("", artworkToken);
  } else setCurrentArtwork("", artworkToken);
  const dur = t?.duration_secs || 0;
  $("#totTime").textContent = fmtDur(dur);
  const sk = $("#seek");
  sk.max = dur > 0 ? dur : 1; sk.value = 0; sk.style.setProperty("--fill", "0%");
  sk.style.setProperty("--buf", "0%"); _bufPct = 0;
  $("#curTime").textContent = "0:00"; _lastTimeTxt = "0:00"; _lastSeekVal = 0;
  _seekCap = { path: path || t?.path || null, cap: dur > 0 ? dur : Infinity };
  scheduleTrackNotification(t, path || t?.path || ""); mediaUpdate(t); renderNpPanel(); primeLyrics(t, path || t?.path || "");
  // NB: Rich Presence is intentionally NOT updated here — updateNowPlaying runs
  // before the wall clock is re-anchored, so the RPC push happens at the real
  // playback start (hardPlay / gapless advance) with an explicit position of 0.
}
async function playFrom(viewIdx) {
  _drainSkips = 0;
  _libraryContinued.clear();
  const wanted = view[viewIdx]?.path;
  queue = uniqueQueuePaths(view.map(t => t.path));
  const startIdx = queue.indexOf(wanted);
  if (startIdx < 0) return;
  history = [];
  if (shuffle) buildShuffle(startIdx);
  await hardPlay(startIdx);
}
// New: when the view came from a search against a playlist/folder AND the user
// picked a hit AND shuffle is NOT restricted to the search, we widen the queue
// to the whole scope. Detection is *semantic*, not via a hidden marker:
// we recompute the unfiltered scope right here (same rule as the search input
// listener, single source of truth) and compare lengths.
async function playInScope(viewIdx) {
  _drainSkips = 0;
  const q = ($("#search")?.value || "").trim();
  if (!q || S().shuffleSearchOnly) { await playFrom(viewIdx); return; }
  // Same scope computation as the #search listener: playlist → playlist paths,
  // source → folder contents, library → library itself.
  let scopeList = library;
  if (active.type === "playlist") {
    const pl = PL.getPlaylists().find(p => p.id === active.id);
    if (pl) {
      const by = new Map(library.map(t => [t.path, t]));
      scopeList = pl.paths.map(p => by.get(p) || ensureOnlineTrack(p)).filter(Boolean);
    }
  } else if (active.type === "source") {
    scopeList = library.filter(t => inFolder(t, active.id));
  }
  // The view is a filtered subset iff it differs in length from the full scope.
  if (scopeList.length > view.length) {
    const first = view[viewIdx];
    if (first) {
      const wanted = first.path;
      queue = uniqueQueuePaths(scopeList.map(t => t.path));
      history = [];
      const at = queue.indexOf(wanted);
      if (at < 0) return;
      if (at > 0) { queue.splice(at, 1); queue.unshift(wanted); }
      if (shuffle) buildShuffle(0);
      await hardPlay(0);
      return;
    }
  }
  await playFrom(viewIdx);
}
// If an online track was downloaded (file named "… [<id>].mp3"), play the local
// file instead of streaming from YouTube (Settings → "Prefer local file").
function effectivePath(path) {
  if (!path) return path;
  if (!isOnline(path)) return path;
  const local = localFileFor(path);
  return local || path;
}
async function startSource(cmd, path, gain) {
  // "remote:<key>" pseudo-paths stream a shared file from a paired device.
  if (String(path).startsWith("remote:")) {
    const t = _remote?.tracks.get(path) || onlineIndex.get(path);
    if (t?._remoteUrl) return invoke(cmd + "_direct", { url: t._remoteUrl, gain });
  }
  // Local files use play/preload; "yt:" pseudo-paths stream via yt-dlp resolution.
  if (isOnline(path)) return invoke(cmd + "_stream", { id: ytId(path), gain });
  return invoke(cmd, { path, gain });
}
let playSeq = 0; // guards against overlapping hardPlay calls (fast double-clicks)
async function hardPlay(i) {
  if (i < 0 || i >= queue.length) return;
  // A cleanup may be waiting on disk I/O. A new playback selection always wins
  // over its later queue rewrite/restart continuation.
  cleanupPlaybackGeneration.advance();
  // Le morceau sortant est valide ICI, tant que wallPos() porte encore son
  // temps joue : hardPlay appelle wallStart(0) plus bas.
  commitPlay();
  // The old progress loop can still run while the new track is resolving.
  // Freeze that hand-off at zero so the previous track's position cannot be
  // painted into the new track (e.g. 234:00 before the backend replies).
  wallStart(0);
  // Blocked track chosen directly (or reached): skip to the next playable one.
  if (isBlocked(queue[i])) {
    const j = nextIndex(i, true);
    if (j >= 0 && j !== i) return hardPlay(j);
    flash("That track is blocked — unblock it to play");
    return;
  }
  _needsStart = false; // a real playback start supersedes any pending resume
  const seq = ++playSeq;
  curIndex = i;
  // Explicitly chosen for playback while it's still a stream: the user wants it
  // after all, so forget the earlier "delete = never bring back" memory and put
  // its online entry back in the library.
  if (isOnline(queue[i]) && !localFileFor(queue[i])) await unsuppress(ytId(queue[i]));
  const path = effectivePath(queue[i]);
  const t = trackByPath(path) || trackByPath(queue[i]);
  updateNowPlaying(t, path); updatePlayingRow(); // show metadata instantly
  hydrateMissingDuration(path, t, seq);
  if (isOnline(path)) {
    $("#nowSub").textContent += " · loading…";
    // New stream: zero the backend download counters and the buffer band so
    // the bar restarts at 0 instead of showing the previous track's tail.
    invoke("reset_stream_progress").catch(() => {});
    _bufPct = 0; $("#seek").style.setProperty("--buf", "0%");
    // Streams take a moment to resolve: silence the previous track right away
    // instead of letting it play over the "loading" state.
    try { const se = await invoke("stop"); curEpoch = Number(se) || curEpoch; } catch {}
    if (seq !== playSeq) return;
  }
  let e;
  try { e = await startSource("play", path, gainFor(t)); }
  catch (err) {
    if (seq !== playSeq) return; // a newer selection took over meanwhile
    try { const se = await invoke("stop"); curEpoch = Number(se) || curEpoch; } catch {}
    playing = false; stopPolling(); setPlayIcon(false); updatePlayingRow(); mediaPlayback();
    rpcStop(t); // playback stopped → drop the progress bar
    if (S().autoAlternativeSources && isOnline(queue[i]) && await findAlternativeSource(queue[i], { play: true })) return;
    autoBlockUnplayableTrack(queue[i], String(err));
    const j = nextIndex(i, true);
    // Bound the cascade like the poll does: without it, ONE play click on a
    // dead-stream auto-advances (and auto-blocks) through the entire playlist.
    if (j >= 0 && j !== i && _playFailSkips < 4) { _playFailSkips++; hardPlay(j); }
    else { _playFailSkips = 0; setCurrentArtwork(""); }
    return;
  }
  if (seq !== playSeq) return; // superseded by a newer click
  curEpoch = Number(e) || 0;
  _playFailSkips = 0; _drainSkips = 0; // clean start — any prior failure streak is over
  playing = true; wallStart(0); updatePlayingRow(); startProgressLoop(); syncPolling(); resumeTrackNotification();
  rpcTrack(t);            // fresh track → progress bar at 0 (honours rpcDelay)
  recordHistory(t, queue[i]);
  armPlayCount(t, queue[i]);
  savePlayback();
  if (t) $("#nowSub").textContent = `${t.artist} — ${t.album}`;
  mediaPlayback();
  // Optionally cache a streamed shared track to the local library as it plays.
  if (_remote?.saveLocal && String(path).startsWith("remote:")) shareSaveRemote(t);
  scheduleArtworkWarmup(seq);
  await schedulePreload();
}

let _preloadFor = null;
async function schedulePreload() {
  const expectedSeq = playSeq;
  const j = S().preloadNext ? nextIndex(curIndex) : -1;
  if (j >= 0 && j !== curIndex) {
    if (_preloadFor === j) return;
    _preloadFor = j;
    queueSettled = false;
    preIndex = j; expectedQueued = 2;
    const path = effectivePath(queue[j]);
    const t = trackByPath(path) || trackByPath(queue[j]);
    try {
      await startSource("preload", path, gainFor(t));
      // Command acceptance only starts preparation. The status poll owns the
      // transition to "settled" once the backend reports both queued sources.
    }
    catch (e) {
      // Preload failed (e.g. stream resolve error): expect only the current
      // track in the sink, so end-of-track recovery can kick in instead of
      // waiting forever for a second entry that will never arrive.
      console.warn("[preload]", e);
      if (expectedSeq === playSeq) {
        preIndex = -1; expectedQueued = 1; _preloadFor = null; queueSettled = true;
      }
    }
  }
  else {
    _preloadFor = null;
    if (expectedSeq === playSeq) {
      preIndex = -1; expectedQueued = 1; queueSettled = true;
    }
  }
}

function scheduleArtworkWarmup(expectedSeq = playSeq) {
  const run = () => {
    if (expectedSeq !== playSeq || !playing || curIndex < 0) return;
    const index = nextIndex(curIndex);
    const track = index >= 0 ? trackByPath(effectivePath(queue[index])) || trackByPath(queue[index]) : null;
    const source = track?.thumbnail || (track ? coverCache.get(albumKey(track)) : "");
    if (source) prepareArtworkData(source).catch(() => {});
  };
  if (window.requestIdleCallback) window.requestIdleCallback(run, { timeout: 1200 });
  else setTimeout(run, 650);
}
// Sink silently emptied while paused (rodio keeps background-buffering a paused
// http stream until the queue drains) → resume() replays NOTHING, no error. If
// the resumed sink is already finished, hard-restart the track at the frozen
// position instead: the fresh play re-resolves the stream URL (the usual cause
// of the drain is an expired googlevideo link).
async function resumeWithRetry() {
  const st = await invoke("status");
  if (st && (st.epoch || 0) === curEpoch && st.finished) {
    const pos = wallPos();
    _skipCommit = true; // a resume, not a finished listen — keep its partial play time
    await hardPlay(curIndex);
    if (pos > 1) { try { await invoke("seek", { secs: pos }); wallSeek(pos); } catch {} }
  }
}
async function togglePlay() {
  // Pause/resume is also a user playback decision: do not let a pending cleanup
  // subsequently restart a track after this action.
  cleanupPlaybackGeneration.advance();
  if (curIndex < 0 && view.length) return playFrom(0);
  if (_needsStart && !playing) {
    // First Play after a session-resume: actually start the restored track and
    // jump to where we left off.
    const pos = _resumePos; _needsStart = false;
    await hardPlay(curIndex);
    if (pos > 1) {
      // Only seek once the engine reports a live position: on a stream,
      // hardPlay returns before yt-dlp resolves the URL, so an immediate seek
      // lands on a not-yet-existent sink and is silently dropped.
      for (let k = 0; k < 20 && playing; k++) {
        const st = await invoke("status").catch(() => null);
        if (st && (st.epoch || 0) === curEpoch && (st.position > 0 || (st.queued || 0) > 0)) break;
        await new Promise(r => setTimeout(r, 150));
      }
      try { await invoke("seek", { secs: pos }); wallSeek(pos); renderSeek(pos); } catch {}
    }
    return;
  }
  const cur = trackByPath(queue[curIndex]);
  if (playing) {
    await invoke("pause"); playing = false; stopPolling(); wallPause(); setPlayIcon(false); savePlayback(); rpcPause(cur);
    // Snap the frozen wall clock onto the engine's REAL position (they drift
    // during stream connects) so the bar shows the true paused spot instead of
    // jumping when playback resumes.
    try {
      const st = await invoke("status");
      if (st && (st.epoch || 0) === curEpoch && st.position > 0 && Math.abs(st.position - wallPos()) > 0.4) { wallSeek(st.position); renderSeek(st.position); }
    } catch {}
  }
  else {
    // Do not resume into a stale sink: if a stream is mid-(re)resolve, `resume`
    // would wake the PREVIOUS track's sink (wrong song over the new state).
    try {
      const st = await invoke("status");
      if (st && (st.epoch || 0) !== curEpoch) return;
    } catch {}
    await invoke("resume"); playing = true; wallResume(); setPlayIcon(true); rpcResume(cur); resumeWithRetry(); startProgressLoop(); syncPolling(); resumeTrackNotification();
  }
  updatePlayingRow(); mediaPlayback();
}
async function next() { const j = nextIndex(curIndex, true); if (j < 0) { runPlaybackTransition(cleanupPlaybackGeneration, () => { playing = false; }); stopPolling(); setPlayIcon(false); updatePlayingRow(); mediaPlayback(); rpcStop(trackByPath(queue[curIndex])); setCurrentArtwork(""); return; } history.push(curIndex); await hardPlay(j); }
async function prev() {
  if (wallPos() > 3) { await invoke("seek", { secs: 0 }); wallSeek(0); return; }
  if (history.length) await hardPlay(history.pop());
  else if (curIndex > 0) await hardPlay(curIndex - 1);
  else { await invoke("seek", { secs: 0 }); wallSeek(0); }
}
// Smooth 60fps progress bar (fill % + time). Runs paused too — the wall clock
// is frozen then, so the writes below no-op via the value guard, but external
// position changes (seek from the media widget, engine re-sync on pause) still
// repaint the bar instead of leaving a stale fill behind the thumb.
let _lastTimeTxt = "", _lastSeekVal = -1;
let _seekCap = { path: null, cap: Infinity };
function renderSeek(p) {
  const el = $("#seek");
  const max = Number(el.max) || 1;
  // Clamp quand la durée est connue (max>1). Mais le wall clock peut afficher
  // "345:12" quand duration_secs est inconnu (max=1) : dans ce cas on clamp
  // sur la durée du morceau si le JS la connaît, sinon on laisse filer (le
  // ranger est limité par le step=0.1 et la position réelle du wall clock).
  if (curIndex >= 0) {
    let cap = max;
    if (max <= 1) {
      // trackByPath scans the whole library, and this runs on every animation
      // frame — memoize it per track instead. max<=1 is the normal state for a
      // freshly resolved stream, so this was the hot path, not the rare one.
      const path = queue[curIndex];
      if (path !== _seekCap.path) _seekCap = { path, cap: trackByPath(path)?.duration_secs || Infinity };
      cap = _seekCap.cap;
    }
    p = Math.min(p, cap);
  }
  el.value = p;
  el.style.setProperty("--fill", `${Math.min(100, (p / max) * 100).toFixed(2)}%`);
  const txt = fmtDur(p);
  if (txt !== _lastTimeTxt) { _lastTimeTxt = txt; $("#curTime").textContent = txt; }
  renderLyricsAt(p);
  _lastSeekVal = p;
}
async function commitSeekSeconds(value) {
  const max = Number($("#seek").max) || 1;
  const seconds = Math.max(0, Math.min(max, Number(value) || 0));
  try { await invoke("seek", { secs: seconds }); } catch {}
  wallSeek(seconds); seeking = false; renderSeek(seconds); mediaPlayback();
  if (playing) startProgressLoop(); // the drag stopped the loop
  if (playing || _rpcPauseTimer) updateRPC(trackByPath(effectivePath(queue[curIndex]) || "") || trackByPath(queue[curIndex]), playing);
}
// Download progress of the current online stream: paints a second band under
// the played fill (--buf) and reports "Chargement… N%" until playback has
// really started. Local tracks report buffered/total = 0 and stay untouched.
let _bufPct = 0;
function renderBuffer(st) {
  if (curIndex < 0) return;
  const online = isOnline(effectivePath(queue[curIndex]) || queue[curIndex]);
  const total = st.total_bytes || 0;
  const pct = online && total > 0 ? Math.min(100, (st.buffered || 0) / total * 100) : 0;
  if (pct !== _bufPct) {
    _bufPct = pct;
    $("#seek").style.setProperty("--buf", pct.toFixed(2) + "%");
  }
  if (!online) return; // nowSub below is stream-only
  const sub = $("#nowSub");
  const t = trackByPath(effectivePath(queue[curIndex])) || trackByPath(queue[curIndex]);
  const base = t ? `${t.artist} — ${t.album}` : "";
  if (pct >= 95) {
    if (sub.textContent !== base) sub.textContent = base;
  } else if (st.position < 0.5) {
    // Rebuild from scratch every tick: appending/replacing on the running text
    // leaked a second "Chargement…" suffix whenever some other code touched nowSub.
    sub.textContent = `${base} · Chargement… ${Math.floor(pct)}%`;
  }
}
  // Le rAF est démarré/arrêté avec la lecture au lieu de tourner à vie : même un
  // rAF dont le corps est un no-op réveille le thread UI 60×/s et maintient le
  // compositeur actif — sur rendu logiciel (WebView2/driver instable), ça
  // contribuait au gel général. On relance à chaque reprise de lecture.
  let _progRaf = 0;
  // Repaint only when something visible changes: the fill moved by a pixel or
  // the displayed second ticked. The old 0.05 s step repainted ~20×/s, and each
  // repaint re-composited the player's blurred glass (backdrop-filter) — on a
  // 3-minute song across ~1000 px that is ~5 repaints/s instead.
  let _seekStep = { max: -1, width: 0, step: 0.05 };
  function seekRepaintStep() {
    const el = $("#seek");
    const max = Number(el.max) || 1, width = el.clientWidth || 0;
    if (max !== _seekStep.max || width !== _seekStep.width) {
      _seekStep = { max, width, step: width > 0 ? Math.max(0.05, max / width) : 0.05 };
    }
    return _seekStep.step;
  }
  window.addEventListener("resize", () => { _seekStep.max = -1; });
  function stopProgressLoop() {
    if (_progRaf) { clearTimeout(_progRaf); _progRaf = 0; }
  }
  function startProgressLoop() {
    if (_progRaf) return;
    if (seeking || curIndex < 0 || !playing || document.hidden) return;
    let step = seekRepaintStep();
    const schedule = () => {
      if (seeking || curIndex < 0 || !playing || document.hidden) { _progRaf = 0; return; } // idle/pause → stop
      const p = wallPos();
      if (Math.abs(p - _lastSeekVal) >= step || Math.floor(p) !== Math.floor(_lastSeekVal)) {
        renderSeek(p);
        if (_seekStep.max !== (Number($("#seek").max) || 1)) step = seekRepaintStep(); // new track length
      }
      // Wake only at the next visible second or seekbar pixel instead of spinning at 60–165 Hz rAF.
      const toNextSec = Math.max(50, (Math.floor(p) + 1 - p) * 1000 + 12);
      const toNextPx = Math.max(80, step * 1000);
      const delay = Math.min(500, toNextSec, toNextPx);
      _progRaf = setTimeout(schedule, delay);
    };
    schedule();
  }
  // The loop above also stops while the window is hidden or the bar is being
  // dragged, but only play/resume restarted it: after minimizing the window or
  // a seek, the music went on while the bar stayed frozen (0:00 after a gapless
  // track change). Restart it as soon as the window is visible again; the
  // status poll restarts it too (see startPolling) as a safety net.
  document.addEventListener("visibilitychange", () => {
    syncPolling();
    if (document.hidden) { stopProgressLoop(); return; }
    if (!playing || curIndex < 0) return;
    renderSeek(wallPos());
    startProgressLoop();
  });

let _posTick = 0;
let _lastAudioErr = "";
let _drainSkips = 0; // consecutive instant-drain auto-advances (failing streams)
let _playFailSkips = 0; // consecutive hardPlay() failures in one cascade
let _pollBusy = false; // un tick encore en vol → on saute celui-ci (pas d'empilement d'IPC)
let _pollTimer = null;
let _pollMs = 0;
function stopPolling() {
  if (_pollTimer) { clearInterval(_pollTimer); _pollTimer = null; _pollMs = 0; }
  stopProgressLoop();
  pauseTrackNotification();
}
function syncPolling() {
  if (!playing || curIndex < 0) { stopPolling(); return; }
  const targetMs = document.hidden ? 800 : 350;
  if (_pollTimer && _pollMs === targetMs) return;
  if (_pollTimer) clearInterval(_pollTimer);
  _pollMs = targetMs;
  _pollTimer = setInterval(pollTick, targetMs);
}
function startPolling() { syncPolling(); }
async function pollTick() {
    if (_pollBusy) return;
    _pollBusy = true;
    try {
      // Paused or idle: shut down timer completely — 0 background wake-ups.
      if (curIndex < 0 || !playing) { stopPolling(); return; }
      if (!_progRaf && !seeking && !document.hidden) startProgressLoop(); // a stopped bar never stays frozen
      const tick = ++_posTick;
      // Check silent audio errors every 2nd tick while playing (halves IPC load).
      if (tick % 2 === 1) {
        try {
          const ae = await invoke("audio_error");
          if (ae && ae !== _lastAudioErr) { _lastAudioErr = ae; flash("Audio: " + ae); console.error("[audio]", ae); }
        } catch {}
      }
      const mediaEvery = document.hidden ? 3 : 4;
      const saveEvery = document.hidden ? 8 : 12;
      if (tick % mediaEvery === 0) mediaPlayback(); // ~1.4–2.4s: keep the desktop widget's position fresh
      if (tick % saveEvery === 0) savePlayback();   // ~4–6s: persist resume point while playing
      const st = await invoke("status"); if (!st) return;
    if ((st.epoch || 0) !== curEpoch) return; // stale: previous sink still up while a play/stream starts
    renderBuffer(st);
    // Re-anchor the wall clock on the engine's real position when they drift
    // (stream connect latency etc.) — kills progress-bar jumps.
    if (queueSettled && st.position > 0.5 && Math.abs(st.position - wallPos()) > 1.5) wallSeek(st.position);
    const queued = st.queued || 0;
    if (!queueSettled) {
      if (queued >= expectedQueued) queueSettled = true;
      else if (queued > 0) return; // still filling up
      // queued === 0 while never settled: the preload silently failed and the
      // current track already ended — fall through to end-of-track recovery.
    }
    if (queueSettled && queued < expectedQueued && queued >= 1 && preIndex >= 0) {
      commitPlay(); // avant wallStart(0), sinon le temps joue est perdu
      runPlaybackTransition(cleanupPlaybackGeneration, () => {
        history.push(curIndex); curIndex = preIndex;
      });
      // A preloaded/gapless handoff is still a brand-new playback generation.
      // It used to bypass hardPlay's duration hydration and kept the raw yt:
      // path, which is why an unknown duration became permanently 0:00 only
      // after several automatic track changes.
      const seq = ++playSeq;
      const path = effectivePath(queue[curIndex]);
      const t = trackByPath(path) || trackByPath(queue[curIndex]);
      wallStart(0); updateNowPlaying(t, path); updatePlayingRow(); mediaPlayback();
      hydrateMissingDuration(path, t, seq);
      rpcTrack(t); recordHistory(t, path); armPlayCount(t, path); savePlayback(); // gapless advance
      await schedulePreload();
    } else if (queued === 0 && playing) {
      // Sink drained: end of queue — or the stream failed to open (e.g. a 403
      // the re-resolver couldn't recover). A real end-of-track means the track
      // actually played; an instant drain with no progress means the stream
      // failed. Recover to the next track, but DON'T cascade through the whole
      // library when every stream is failing — stop after a few dry skips.
      const playedReal = wallPos() > 1.2 || (st.position || 0) > 1.2;
      if (playedReal) _drainSkips = 0;
      const j = nextIndex(curIndex);
      if (j >= 0 && _drainSkips < 4) {
        if (!playedReal) _drainSkips++;
        // First dry drain: retry THE SAME track once with a fresh stream —
        // exactly what pause-then-resume used to fix by hand (the skip landed
        // on a stream that failed to open). Only then give up and advance.
        if (!playedReal && _drainSkips === 1) { await hardPlay(curIndex); }
        else {
          if (!playedReal) autoBlockUnplayableTrack(queue[curIndex], "unplayable stream");
          history.push(curIndex); await hardPlay(j);
        }
      } else if (j >= 0) {
        runPlaybackTransition(cleanupPlaybackGeneration, () => { playing = false; });
        stopPolling();
        setPlayIcon(false); updatePlayingRow(); mediaPlayback();
        setCurrentArtwork("");
        _drainSkips = 0;
        flash("Playback keeps failing (stream errors) — stopped. Try again in a moment.");
      } else { // queue drained naturally → stop
        commitPlay(); wallPause(); savePlayback(); // the last track's played time was being lost (wallPos kept drifting)
        runPlaybackTransition(cleanupPlaybackGeneration, () => { playing = false; });
        stopPolling();
        setPlayIcon(false); updatePlayingRow(); mediaPlayback(); rpcStop(trackByPath(queue[curIndex]));
        setCurrentArtwork("");
      }
    }
    } finally { _pollBusy = false; }
}

// Keep wheel input native and one-to-one. The previous rAF interpolator
// multiplied deltas then kept chasing a stale target, which felt like skating
// and fought scrollbar/touch input. CSS handles controlled smoothing for
// keyboard and programmatic moves; this listener only protects modal isolation.
function scrollableFrom(node) {
  let el = node;
  while (el && el.nodeType === 1 && el !== document.body) {
    if (el.scrollHeight - el.clientHeight > 1) {
      const oy = getComputedStyle(el).overflowY;
      if (oy === "auto" || oy === "scroll") return el;
    }
    el = el.parentElement;
  }
  return null;
}
function onWheelSmooth(e) {
  if (e.ctrlKey || e.defaultPrevented) return; // let pinch-zoom through
  const el = scrollableFrom(e.target);
  // Modal open → block the background from scrolling behind it.
  const modal = document.querySelector(".modal-backdrop:not([hidden])");
  if (modal && (!el || !modal.contains(el))) { e.preventDefault(); return; }
}
function initSmoothScroll() {
  window.addEventListener("wheel", onWheelSmooth, { passive: false });
}

// ─── Interface arrangement: hide/collapse sections, dock the up-next panel ───
function applyUiPrefs() {
  const s = S();
  $("#navHistory").hidden = s.uiNavHistory === false || !(Number(s.historyLimit) > 0);
  $("#navStats").hidden = s.uiNavStats === false;
  $("#navYtFeed") && ($("#navYtFeed").hidden = s.uiNavYtFeed === false || !s.ytFeedEnabled);
  // Sources now live in a topbar dropdown — hiding the section hides its button.
  const srcWrap = document.querySelector(".top-drop-wrap");
  if (srcWrap) srcWrap.hidden = !s.uiSources;
  $("#pickBtn").hidden = !s.uiSrcButtons;
  $("#manualBtn").hidden = !s.uiSrcButtons;
  $("#secPlaylists").hidden = !s.uiPlaylists;
  if ($("#importPlaylistBtn")) $("#importPlaylistBtn").hidden = s.uiImportBtn === false;
  // Hide the whole row, not just the select: the sort icon lives beside it now,
  // so hiding the select alone would leave a stray icon on an empty strip.
  // Derive the inline display from the column headers so toggling the setting
  // applies at once without waiting for the next render, and without showing
  // the row on views that have no track list.
  $("#sortSel").hidden = !s.uiSortSel;
  const lt = $("#listTools");
  if (lt) {
    lt.hidden = !s.uiSortSel;
    lt.style.display = (!s.uiSortSel || $("#listHead").style.display === "none") ? "none" : "";
  }
  $("#secPlaylists").classList.toggle("collapsed", !!s.collPlaylists);
  document.body.classList.toggle("np-docked", !!s.npDocked);
  $("#npPin")?.classList.toggle("active", !!s.npDocked);
  $("#shuffleBtn").hidden = s.uiPlayerShuffle === false;
  $("#repeatBtn").hidden = s.uiPlayerRepeat === false;
  $(".volume").hidden = s.uiPlayerVolume === false;
  $(".progress").hidden = s.uiPlayerProgress === false;
  $(".now").hidden = s.uiPlayerNow === false;
  for (const preset of ["balanced", "focus", "compact"]) document.body.classList.toggle(`layout-${preset}`, (s.uiLayout || "balanced") === preset);
  applyListCols();
}

// Track-list column visibility ("Album" / duration) — a body class hides the
// column everywhere at once (header + every row), driven purely by settings.
function applyListCols() {
  const s = S();
  document.body.classList.toggle("col-no-album", !s.colAlbum);
  document.body.classList.toggle("col-no-dur", !s.colDur);
}

// ─── Now Playing panel: big artwork + track info + up-next queue ───
let npOpen = false;
// Push vs float is decided from the REAL width left over next to the drawer —
// not from a CSS breakpoint (those are in CSS px and lied under Windows
// display scaling, leaving the drawer glued over the content). Whenever the
// sidebar + a usable track list still fit (~430px), the whole app shrinks
// around the drawer; only truly narrow windows keep the phone-style overlay.
function updateNpPush() {
  const eff = Math.min(Number(S().npW) || 330, Math.max(window.innerWidth * 0.34, 260));
  // ≥700px matches the phone-overlay CSS breakpoint: below it the class would
  // be set only for the stylesheet to neutralize it — don't set it at all.
  // The 430px floor keeps the track list usable once the drawer takes its cut.
    const roomy = window.innerWidth >= 700 && window.innerWidth - eff >= 430;
    // The PIN decides whether the drawer is part of the layout or floats over
    // it. It used to only drop the shadow, while window width alone decided
    // the push — so the button appeared to do almost nothing, and a wide
    // window handed you a docked panel you never asked for. Pinned and roomy:
    // the app shrinks and the drawer becomes a real column. Otherwise it
    // overlays the content.
    document.body.classList.toggle("np-push", npOpen && !!S().npDocked && roomy);
    // Says why pinning did nothing when the window is too narrow to split.
    const pin = $("#npPin");
    if (pin) pin.title = !S().npDocked
      ? "Pin — make the panel part of the layout instead of floating over it"
      : (roomy ? "Unpin — let the panel float over the content" : "Pinned — the window is too narrow to give it its own column");
    updateNarrowClasses();
}

// The track list dropped its Album column on a viewport media query, but the
// viewport is not what the list actually gets: collapsing the sidebar gives it
// ~270px more, pinning the drawer takes ~330px away, and neither moves the
// window. So a wide window with the drawer docked squeezed Album down to a few
// characters, while a narrow window with the sidebar hidden had room to spare
// and hid it anyway. Measure the element and let the real width decide.
const NARROW_AT = 560;   // below this the Album column stops being readable
const TIGHT_AT  = 420;   // below this even the duration column has to go
function updateNarrowClasses() {
  const host = $("#trackList") || $(".main");
  if (host) {
    const w = host.clientWidth;
    if (w) {             // 0 = hidden view; keep whatever is already set
      document.body.classList.toggle("main-narrow", w < NARROW_AT);
      document.body.classList.toggle("main-tight", w < TIGHT_AT);
    }
  }
  updateSideClasses();
  applyIconOnly();
}

// Sidebar rows lost the wrong thing when the sidebar was dragged narrow: the
// playlist NAME is the only flexible item in the row, so it absorbed every
// pixel of the shortfall and disappeared entirely, leaving a cover, a track
// count and two badges identifying nothing. The name is the content; the
// decorations are what should give way, in that order.
const SIDE_NARROW_AT = 205;   // drop the track count
const SIDE_TIGHT_AT  = 158;   // drop the storage summary too
function updateSideClasses() {
  const side = document.querySelector(".sidebar");
  if (!side) return;
  const w = side.clientWidth;
  if (!w) return;
  document.body.classList.toggle("side-narrow", w < SIDE_NARROW_AT);
  document.body.classList.toggle("side-tight", w < SIDE_TIGHT_AT);
}

// "auto" keeps the labels while the list header has room for them beside the
// title, and drops them the moment they would push the actions onto a second
// row. Tooltips carry the meaning in every mode.
function applyIconOnly() {
  const mode = S().iconOnly || "auto";
  const on = mode === "always" || (mode === "auto" && !headerFitsLabels());
  document.body.classList.toggle("icon-only", on);
}
let _headerFit = { key: "", fits: true };
function headerFitsLabels() {
  const head = $("#viewHead");
  const actions = head?.querySelector(".vh-actions");
  const text = head?.querySelector(".vh-txt");
  if (!actions || !text || !actions.querySelector(".btn-line")) return true;
  // Resizes fire this on every frame; only a new width or new header content
  // needs the labelled layout measured again.
  const key = head.clientWidth + "|" + head.className + "|" + actions.textContent;
  if (key === _headerFit.key) return _headerFit.fits;
  document.body.classList.remove("icon-only");
  const fits = actions.offsetTop < text.offsetTop + text.offsetHeight;
  _headerFit = { key, fits };
  return fits;
}
function npIsPinned() { return !!S().npDocked && window.innerWidth >= 700; }
function toggleNpPanel(force) {
  npOpen = force !== undefined ? force : !npOpen;
  if (npOpen && dlOpen && !npIsPinned()) { dlOpen = false; dlRender(); }
  $("#npPanel").hidden = !npOpen;
  document.body.classList.toggle("np-open", npOpen);
  updateNpPush();
  SETTINGS.setSetting("uiNpOpen", npOpen);
  if (npOpen) renderNpPanel();
}
window.addEventListener("resize", updateNpPush);
function renderNpPanel() {
  if (!npOpen) return;
  const path = curIndex >= 0 ? queue[curIndex] : null;
  const eff = path ? effectivePath(path) : null;
  const t = path ? (trackByPath(eff) || trackByPath(path)) : null;
  const art = $("#ovArt");
  if (t) {
    setArtPlaceholder(art, t);
    if (S().showArt) {
      if (t.thumbnail) setArtImg(art, t.thumbnail);
      else { const cov = coverCache.get(albumKey(t)); if (cov) setArtImg(art, cov); else fetchCover(t); }
    }
    // innerHTML: the title carries the storage badge, like the mini player.
    $("#ovTitle").innerHTML = `${esc(t.title)}${netBadge(eff || t.path)}`;
    $("#ovSub").textContent = t.artist;
    // "local file" was a lie for a downloaded YouTube track: the path still
    // starts with yt: while a local twin exists, so isOnline() reported
    // streaming when the audio was coming off the disk. Ask the same question
    // netBadge asks, and colour the answer to match its pill.
    const streamed = isOnline(eff) && !localFileFor(eff);
    $("#ovMeta").innerHTML = `${esc(t.album)}${t.duration_secs ? ` · ${fmtDur(t.duration_secs)}` : ""} · <span class="ov-st ${streamed ? "on" : "loc"}">${streamed ? "streaming" : "local file"}</span>`;
  } else {
    art.classList.remove("has-cover"); art.style.backgroundImage = ""; art.style.background = "var(--bg-3)"; art.innerHTML = IC.music;
    delete art.dataset.artUrl; delete art.dataset.artWanted;   // cancels any still upgrade in flight
    art.style.aspectRatio = ""; art.style.backgroundSize = ""; art.style.backgroundPosition = "";
    $("#ovTitle").textContent = "Nothing playing"; $("#ovSub").textContent = ""; $("#ovMeta").textContent = "";
  }
  // Up next — same list for sequential AND shuffle (pre-computed order).
  const items = upcomingIndexes(25).map(qi => ({ qi }));
  if (curIndex >= 0 && queue.length) {
    if (repeatMode === "one") items.push({ note: "Repeat one — this track loops" });
    else if (!items.length) items.push({ note: "End of queue" });
    else if (shuffle) items.push({ note: "Shuffled order" });
  }
  const host = $("#upNextList");
  host.innerHTML = items.length
    ? items.map(it => {
        if (it.note) return `<div class="nx-note">${it.note}</div>`;
        const p = queue[it.qi];
        const tr = trackByPath(effectivePath(p)) || trackByPath(p);
        if (!tr) return "";
        return `<div class="nx-row" data-qi="${it.qi}" title="${esc(tr.title)}">${artCell(tr)}
          <span class="nx-meta"><span class="t"><span class="tt">${esc(tr.title)}</span>${netBadge(p)}</span><span class="s">${esc(tr.artist)}</span></span>
          <span class="nx-dur">${fmtDur(tr.duration_secs)}</span></div>`;
      }).join("")
    : `<div class="nx-note">Queue is empty — play something.</div>`;
  host.querySelectorAll("[data-qi]").forEach(el => {
    el.addEventListener("click", () => { history.push(curIndex); hardPlay(Number(el.dataset.qi)); });
    // Up-next rows get the standard track menu too — same as a playlist row.
    el.addEventListener("contextmenu", (e) => {
      const p = queue[Number(el.dataset.qi)];
      if (!p) return;
      e.preventDefault();
      selected.clear(); selected.add(p);
      anchorIdx = view.findIndex(t => t.path === p);
      refreshSelectionUI();
      openContextMenu(e.clientX, e.clientY);
    });
  });
}

// ─── Windows media controls (SMTC) ───
// Pushes track + playback state to Windows so the media flyout and media keys see
// the player; their commands come back as "media" events.
async function mediaUpdate(t) {
  if (!IS_NATIVE || !t) return;
  try {
    await invoke("media_update", {
      title: t.title || "", artist: t.artist || "", album: t.album || "",
      art: t.thumbnail || "", durationSecs: t.duration_secs || 0, path: t.path || "",
    });
  } catch (e) { console.error("[mpris meta]", e); }
}
async function mediaPlayback() {
  if (!IS_NATIVE || curIndex < 0) return;
  try { await invoke("media_playback", { playing, positionSecs: wallPos() }); }
  catch (e) { console.error("[mpris state]", e); }
}
function listenDlEvents() {
  if (!IS_NATIVE || !T.event?.listen) return;
  T.event.listen("dl", ({ payload }) => {
    try { const { id, pct } = typeof payload === "string" ? JSON.parse(payload) : payload; dlProgress(id, Number(pct) || 0); }
    catch {}
  }).catch(e => console.error("[dl listen]", e));
  // Self-update download progress (Windows installer / Android APK).
  T.event.listen("apkdl", ({ payload }) => {
    try {
      const pct = Math.max(0, Math.min(100, Math.round(Number((typeof payload === "string" ? JSON.parse(payload) : payload).pct) || 0)));
      const kind = IS_ANDROID ? "APK" : "installer";
      _updPct = pct;
      if (_apkTask) taskUpdate(_apkTask, { pct, detail: `downloading ${kind}… ${pct}%` });
      if (updateBusy && _updStage === "downloading") {
        const ver = availableVersion ? ` v${availableVersion}` : "";
        setUpdateStatus(`Update${ver} in progress — downloading ${kind} (${pct}%)…`, { stage: "downloading" });
      }
    } catch {}
  }).catch(() => {});
}
let _apkTask = null;

function listenMediaEvents() {
  if (!IS_NATIVE || !T.event?.listen) return;
  T.event.listen("media", async ({ payload }) => {
    const msg = String(payload || "");
    if (msg === "toggle") return togglePlay();
    if (msg === "play") { if (!playing) togglePlay(); return; }
    if (msg === "pause") { if (playing) togglePlay(); return; }
    if (msg === "next") return next();
    if (msg === "previous") return prev();
    if (msg.startsWith("position:")) {
      const s = Math.max(0, Number(msg.slice(9)) || 0);
      await invoke("seek", { secs: s }); wallSeek(s);
      renderSeek(s); mediaPlayback();
      return;
    }
    if (msg.startsWith("seekby:")) {
      const d = Number(msg.slice(7)) || 0;
      const s = Math.max(0, wallPos() + d);
      await invoke("seek", { secs: s }); wallSeek(s);
      renderSeek(s); mediaPlayback();
    }
  }).catch(e => console.error("[mpris listen]", e));
}

// ─── Notifications + Rich Presence ───
let _notifChecked = false, _notifGranted = false;
async function ensureNotifPerm() {
  if (_notifChecked) return _notifGranted;
  try {
    _notifGranted = await T.core.invoke("plugin:notification|is_permission_granted");
    if (!_notifGranted) { const r = await T.core.invoke("plugin:notification|request_permission"); _notifGranted = r === "granted"; }
  } catch (e) { console.error("[notif perm]", e); _notifGranted = false; }
  _notifChecked = true; return _notifGranted;
}
// The track-change toast waits until the song has really played 5 s. It used
// to fire as soon as a track was shown: skipping through a queue sent one toast
// per track, and the paused track restored at launch got one too. Ticks only
// count while playing, and the wall clock must have passed 5 s as well — it is
// re-anchored at the real start, so a stream's loading time does not count.
const TRACK_NOTIFY_AFTER_SECS = 5;
let _trackNotifyTimer = null;
let _pendingTrackNotify = null;
function pauseTrackNotification() {
  if (_trackNotifyTimer) { clearInterval(_trackNotifyTimer); _trackNotifyTimer = null; }
}
function resumeTrackNotification() {
  if (_trackNotifyTimer || !playing || !_pendingTrackNotify) return;
  const { t, path } = _pendingTrackNotify;
  scheduleTrackNotification(t, path, _pendingTrackNotify.played);
}
function scheduleTrackNotification(t, path, initialPlayed = 0) {
  clearInterval(_trackNotifyTimer); _trackNotifyTimer = null;
  _pendingTrackNotify = null;
  if (!IS_NATIVE || !S().notifyOnChange || !t || !path) return;
  let played = initialPlayed;
  _pendingTrackNotify = { t, path, played };
  if (!playing) return; // event-driven: wait until playback actually starts (0 idle wake-ups)
  _trackNotifyTimer = setInterval(() => {
    const cur = curIndex >= 0 ? queue[curIndex] : null;
    if (!cur || (cur !== path && effectivePath(cur) !== path)) { clearInterval(_trackNotifyTimer); _trackNotifyTimer = null; _pendingTrackNotify = null; return; }
    if (playing) played++;
    if (_pendingTrackNotify) _pendingTrackNotify.played = played;
    if (played >= TRACK_NOTIFY_AFTER_SECS && wallPos() >= TRACK_NOTIFY_AFTER_SECS) {
      clearInterval(_trackNotifyTimer); _trackNotifyTimer = null; _pendingTrackNotify = null;
      notifyTrack(t);
    }
  }, 1000);
}
async function notifyTrack(t) {
  if (!IS_NATIVE || !S().notifyOnChange || !t) return;
  if (!(await ensureNotifPerm())) return;
  try { await T.core.invoke("plugin:notification|notify", { options: { title: t.title, body: `${t.artist} — ${t.album}` } }); }
  catch (e) { console.error("[notify]", e); }
}
// posOverride: pass 0 when a track has just started so Discord's progress bar
// resets to the beginning — relying on wallPos() there is wrong because the wall
// clock isn't re-anchored (wallStart(0)) until playback is actually confirmed,
// so it would still report the PREVIOUS track's elapsed time.
// Discord only accepts http(s) artwork. Local files saved from YouTube carry
// their video id in the name, so they get the public thumbnail instead of none.
function rpcArtwork(t) {
  const thumb = String(t?.thumbnail || "");
  return /^https?:\/\//i.test(thumb) ? thumb : youtubeThumbnailFor(t?.path || "");
}
function rpcPayload(t, isPlaying, posOverride) {
  return {
    clientId: S().rpcClientId, title: t?.title || "", artist: t?.artist || "", playing: !!isPlaying,
    art: rpcArtwork(t), durationSecs: t?.duration_secs || 0,
    positionSecs: posOverride != null ? posOverride : wallPos(),
    target: S().rpcTarget || "auto",
  };
}
const RPC_APP_LABEL = { discord: "Discord", ptb: "Discord PTB", canary: "Discord Canary" };
const rpcClientLabel = c => `${RPC_APP_LABEL[c.kind] || "Discord"}${c.user ? ` (${c.user})` : ""}`;
async function updateRPC(t, isPlaying, posOverride) {
  if (!IS_NATIVE || !S().rpcEnabled || !S().rpcClientId) return;
  try { await invoke("rpc_update", rpcPayload(t, isPlaying, posOverride)); }
  catch (e) { console.error("[rpc]", e); }
}
async function clearRPC() { if (IS_NATIVE) { try { await invoke("rpc_clear"); } catch {} } }
const RPC_APP_ID = /^\d{17,20}$/;
function setRpcStatus(text, error = false) {
  const el = $("#setRpcStatus");
  if (!el) return;
  el.textContent = text;
  el.classList.toggle("set-error", error);
}
// Settings → Test: one real round-trip to the local Discord client, with the
// reason shown in place instead of a console line nobody reads.
async function testRPC() {
  const id = String($("#setRpcId")?.value || "").trim();
  if (!RPC_APP_ID.test(id)) { setRpcStatus("Enter the 17–20 digit Application ID first.", true); return; }
  if (id !== S().rpcClientId) SETTINGS.setSetting("rpcClientId", id);
  if (!IS_NATIVE) { setRpcStatus("Discord can only be reached from the installed app.", true); return; }
  setRpcStatus("Contacting Discord…");
  const t = curIndex >= 0 ? (trackByPath(effectivePath(queue[curIndex]) || "") || trackByPath(queue[curIndex])) : null;
  try {
    const running = await invoke("rpc_clients", { clientId: id });
    const shown = await invoke("rpc_update", rpcPayload(t || { title: "Music Player", artist: "Ready" }, !!(t && playing)));
    const where = (Array.isArray(shown) ? shown : []).map(rpcClientLabel).join(" + ") || "Discord";
    const found = running.map(rpcClientLabel).join(", ");
    if (!S().rpcEnabled) { await clearRPC(); setRpcStatus(`Found: ${found}. Tick “Show on Discord” to display your tracks on ${where}.`); }
    else setRpcStatus(`Shown on ${where}. Running: ${found}.`);
  } catch (e) {
    setRpcStatus(`${String(e).slice(0, 140)}. Is the chosen Discord app open on this PC?`, true);
  }
}

// Discord RPC policy layer (Settings → Discord Rich Presence):
//  • rpcDelay: wait N s before showing a NEW track — skipping quickly through
//    several tracks won't spam Discord ("titles apart" effect: only what you
//    settle on shows).  • rpcPauseClear: N s after pausing, remove the presence
//    entirely (0 = immediately). On resume the presence comes back at once.
let _rpcDelayTimer = null, _rpcPauseTimer = null;
function _rpcClearTimers() { clearTimeout(_rpcDelayTimer); clearTimeout(_rpcPauseTimer); _rpcDelayTimer = _rpcPauseTimer = null; }
function rpcTrack(t) { // a new track just started playing
  clearTimeout(_rpcPauseTimer); _rpcPauseTimer = null;
  clearTimeout(_rpcDelayTimer);
  const delay = Math.max(0, Number(S().rpcDelay) || 0) * 1000;
  if (!delay) { updateRPC(t, true, 0); return; }
  _rpcDelayTimer = setTimeout(() => { if (playing && curIndex >= 0) updateRPC(t, true, 0); }, delay);
}
function rpcResume(t) { clearTimeout(_rpcPauseTimer); _rpcPauseTimer = null; updateRPC(t, true); }
function rpcPause(t) {
  clearTimeout(_rpcDelayTimer);
  const secs = Math.max(0, Number(S().rpcPauseClear) || 0);
  if (secs <= 0) { _rpcClearTimers(); clearRPC(); return; } // remove presence at once
  // Push the paused state RIGHT NOW: without this the last "playing" activity
  // (with live timestamps) stays up and Discord's counter keeps running.
  updateRPC(t, false);
  clearTimeout(_rpcPauseTimer);
  _rpcPauseTimer = setTimeout(() => { if (!playing) clearRPC(); }, secs * 1000); // …then remove it
}
// Playback fully stopped (queue drained / explicit stop): remove the presence —
// a stale "Paused — <last track>" card lingering forever is worse than nothing.
function rpcStop() { _rpcClearTimers(); clearRPC(); }

// ─── Library (persisted) ───
async function saveLibrary({ strict = false } = {}) {
  // Never write over a library we failed to read — that turns a transient read
  // error into permanent data loss.
  if (_libraryLoadFailed) {
    const error = new Error("library save refused: this session never loaded it");
    if (strict) throw error;
    console.warn("[library]", error.message);
    return;
  }
  // Last-line guard: never persist two rows for the SAME SONG, whatever path code
  // inserted them. Identity is musical (trackKey), not path-string — so a
  // "yt:<id>" + its local mp3 (with or without [id]) collapse to ONE entry.
  if (library.length) {
    const seenPath = new Set(); const byKey = new Map(); let dup = 0;
    for (const t of library) {
      if (seenPath.has(t.path)) { dup++; continue; } seenPath.add(t.path); // same exact path: drop
      const k = trackKey(t);
      if (!k) { byKey.set(Symbol(), t); continue; } // unkeyable: keep as-is
      const prev = byKey.get(k);
      if (!prev) { byKey.set(k, t); continue; }
      dup++;
      const winner = trackRichness(t) >= trackRichness(prev) ? t : prev; // richer/local wins
      if (winner !== prev) byKey.set(k, t);
      // Keep the winner's richer metadata (the loser may hold the local file).
    }
    if (dup) {
      diagnostics.record("info", "library", "duplicates_merged", `${dup} duplicate song entries merged by musical identity`);
      const paths = new Set(); const out = [];
      for (const t of byKey.values()) if (!paths.has(t.path)) { paths.add(t.path); out.push(t); }
      library = out;
    }
  }
  _localIdx.built = false; // library changed → drop the videoId→paths index
  enrichLibrary();
  try {
    await storeSave("library", JSON.stringify({ folders, tracks: library }));
  } catch (error) {
    if (strict) throw error;
    console.error("[library] save:", error);
  }
}
// Set when the library file could not be READ (or was corrupt). While it is on,
// saveLibrary refuses to write: an unreadable library.json used to surface as
// "you have no music", adoptPlaylistOnline then refilled `library` with the yt:
// paths from the playlists, and the first save overwrote the real file with only
// the online entries. One bad launch, whole local library gone — and that is
// exactly the "everything is online-only now" report.
let _libraryLoadFailed = false;
async function loadLibrary() {
  let raw = "";
  try { raw = await storeLoadStrict("library"); }
  catch (e) {
    _libraryLoadFailed = true;
    console.error("[library] load failed:", e);
    flash("Library file unreadable — it will NOT be overwritten this session");
    return;
  }
  if (!raw) return; // genuinely absent (first run, or cleared on purpose)
  try {
    const d = JSON.parse(raw);
    folders = Array.isArray(d.folders) ? d.folders : [];
    library = Array.isArray(d.tracks) ? d.tracks : [];
  } catch (e) {
    _libraryLoadFailed = true;
    console.error("[library] corrupt JSON:", e);
    flash("Library file corrupt — it will NOT be overwritten this session");
  }
}
// Heal path aliasing: the SAME file reached through two spellings gives two
// entries — every track shows up twice. Sources of aliases seen in the wild:
// symlinked folders (~/Desktop/music → ~/Data/music), /home vs /var/home
// (symlink on the host, two BIND MOUNTS inside the distrobox container — which
// plain prefix rewriting missed), pickers returning realpaths. So: canonicalize
// EVERY track path (one batch IPC call — the backend folds bind-mount aliases
// too), remap playlists in bulk, then drop the duplicates that collapse.
// Runs at every startup; a clean library is a fast no-op.
async function normalizeLibraryPaths() {
  if (!IS_NATIVE || !library.length) return;
  let changed = false;
  for (let i = 0; i < folders.length; i++) {
    try {
      const c = await invoke("canon_path", { path: folders[i] });
      if (c && c !== folders[i]) { folders[i] = c; changed = true; }
    } catch {}
  }
  const nf = [...new Set(folders)];
  if (nf.length !== folders.length) { folders = nf; changed = true; }
  try {
    const canon = await invoke("canon_paths", { paths: library.map(t => t.path) });
    if (Array.isArray(canon) && canon.length === library.length) {
      const remap = new Map();
      for (let i = 0; i < library.length; i++) {
        const np = canon[i];
        if (np && np !== library[i].path) { remap.set(library[i].path, np); library[i].path = np; changed = true; }
      }
      if (remap.size) PL.replaceMany(remap);
    }
  } catch (e) { console.error("[canon]", e); }
  const byP = new Map();
  for (const t of library) {
    const prev = byP.get(t.path);
    if (!prev) byP.set(t.path, t);
    else if (!prev.thumbnail && t.thumbnail) byP.set(t.path, t); // keep the richer entry
  }
  if (byP.size !== library.length) {
    flash(`Library cleaned — ${library.length - byP.size} duplicate entr${library.length - byP.size === 1 ? "y" : "ies"} merged`);
    library = [...byP.values()];
    changed = true;
  }
  if (changed) { await saveLibrary(); console.warn("[library] paths normalized / duplicates removed"); }
}
// Suppressed ids (downloads deleted on purpose): their online entry stays out
// of the library and every playlist — scans/adoption/relinks would undo the
// deletion at every launch without this. Returns true when something changed.
// Ids whose local file turned out to still exist have already been lifted
// (fs_exists pass in init), so any local path still indexed under the id is
// a leftover ghost row and goes too.
function applySuppressedFilter() {
  if (!suppressedSet.size || !library.length) return false;
  const hide = new Set();
  for (const id of suppressedSet) {
    for (const p of _localIdx.byId.get(id) || []) hide.add(p);
    hide.add("yt:" + id);
  }
  const before = library.length;
  library = library.filter(t => !hide.has(t.path));
  let plChanged = false;
  for (const pl of PL.getPlaylists()) {
    const n = pl.paths.length;
    pl.paths = pl.paths.filter(p => !hide.has(p));
    if (pl.paths.length !== n) plChanged = true;
  }
  if (plChanged) PL.persist();
  return library.length !== before || plChanged;
}
// The user explicitly chose the track again (direct play / download): the
// deletion it came from is forgotten so the normal online↔local flow resumes.
async function unsuppress(vid) {
  if (!vid || !suppressedSet.delete(vid)) return;
  saveSuppressed();
  if (!library.some(t => t.path === "yt:" + vid)) {
    const t = ensureOnlineTrack("yt:" + vid);
    if (t) { library.push(t); await saveLibrary(); await saveOnline(); refreshView(); }
  }
}
// Shed the suppression synchronously (downloadTracks can't await): the set is
// updated now, the library restore runs in the background.
function unsuppressNow(vid) { if (vid && suppressedSet.has(vid)) unsuppress(vid); }
async function addSource(path) {
  path = String(path || "").trim().replace(/^["']|["']$/g, "").trim();
  if (!path) return;
  // Folder pickers can return an alias of an already-added source (symlinked
  // /home vs /var/home): canonicalize before comparing, or the same folder
  // gets scanned twice under two spellings and every track doubles.
  if (IS_NATIVE) { try { path = await invoke("canon_path", { path }); } catch {} }
  const existing = folders.find(f => samePath(f, path));
  if (existing) path = existing;
  flash(`Scanning ${baseName(path)}…`);
  let tracks;
  try { tracks = await invoke("scan", { paths: [path] }); }
  catch (error) {
    console.error("[source] add", error);
    flash(`Could not add ${baseName(path)} · ${error}`);
    return false;
  }
  const found = Array.isArray(tracks) ? tracks : [];
  const seen = new Set(library.map(t => t.path));
  library = library.concat(found.filter(t => !seen.has(t.path)));
  applySuppressedFilter(); // a rescan must not resurrect a deleted-on-purpose track
  if (!folders.includes(path)) folders.push(path);
  if (IS_NATIVE) { invoke("register_roots", { paths: [path] }).catch(() => {}); }
  await saveLibrary();
  renderSources();
  if (folders.includes(path)) openSource(path);
  else showLibrary();
  flash(`Added ${baseName(path)} · ${found.length} song${found.length === 1 ? "" : "s"}`);
  return true;
}
async function rescanAll() {
  if (!folders.length) { flash("No sources to refresh"); return; }
  const list = [...folders];
  const tid = taskStart("Refreshing library", { detail: `${list.length} folder${list.length === 1 ? "" : "s"}`, pct: 0 });
  let total = 0;
  for (let i = 0; i < list.length; i++) {
    taskUpdate(tid, { detail: baseName(list[i]), pct: (i / list.length) * 100 });
    total += await diffFolder(list[i]);
  }
  await saveLibrary(); renderSources();
  // Refresh the view only if the user is still looking at the library/source.
  if (active.type === "source" && folders.includes(active.id)) openSource(active.id);
  else if (active.type === "source" || active.type === "library") showLibrary();
  taskEnd(tid, { detail: total ? `${total} new song${total === 1 ? "" : "s"}` : "up to date", ttl: 6000 });
  flash(total ? `${total} new song${total === 1 ? "" : "s"} found` : "Library up to date");
}
async function pickFolder() {
  closeSourcesDrop();
  if (!IS_NATIVE) { const p = await askText("Add a folder", { placeholder: "Folder path" }); if (p) await addSource(p); return; }
  // Android has no system folder picker through the dialog plugin (it silently
  // returns nothing → the button "does nothing"). Ask for the path directly,
  // prefilled with the standard Music folder.
  if (IS_ANDROID) {
    const p = await askText("Add a folder", { placeholder: ANDROID_MUSIC_DIR, value: ANDROID_MUSIC_DIR });
    if (p) await addSource(p);
    return;
  }
  const btn = $("#pickBtn"); btn.disabled = true;
  try {
    const picked = await T.core.invoke("plugin:dialog|open", { options: { directory: true, multiple: false, title: "Choose a music folder" } });
    const path = Array.isArray(picked) ? picked[0] : picked;
    if (path) await addSource(path);
  } catch (e) { console.error("[dialog]", e); const p = await askText("Add a folder", { placeholder: IS_ANDROID ? ANDROID_MUSIC_DIR : "Folder path" }); if (p) await addSource(p); }
  finally { btn.disabled = false; }
}
async function addManual() {
  closeSourcesDrop();
  const p = await askText("Add a folder", { placeholder: "D:\\Music" });
  if (p) await addSource(p);
}

// ─── Settings ───
function applyAccent() {
  // "custom" = the two Custom accent pickers; anything else comes from ACCENTS.
  const [a, b] = S().accent === "custom"
    ? [S().customAccentA || "#8B5CF6", S().customAccentB || "#A78BFA"]
    : (SETTINGS.ACCENTS[S().accent] || SETTINGS.ACCENTS.violet);
  document.documentElement.style.setProperty("--accent", a);
  document.documentElement.style.setProperty("--accent-2", b);
}
let _bgCachePath = "", _bgCacheData = "";
function hexRgb(h) { h = String(h || "#000").replace("#", ""); return [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16) || 0); }
function mixHex(hex, rgb, p) { const a = hexRgb(hex); return "#" + a.map((x, i) => Math.round(x + (rgb[i] - x) * p).toString(16).padStart(2, "0")).join(""); }
// "Custom" theme: three user colors, all shades derived.
function customTheme(s) {
  const W = [255, 255, 255];
  const panelRgb = hexRgb(s.customPanel);
  return {
    "--bg-0": s.customBg, "--bg-1": s.customPanel,
    "--bg-2": mixHex(s.customPanel, W, 0.05), "--bg-3": mixHex(s.customPanel, W, 0.10), "--bg-4": mixHex(s.customPanel, W, 0.17),
    "--tx-1": s.customText, "--tx-2": mixHex(s.customText, panelRgb, 0.38), "--tx-3": mixHex(s.customText, panelRgb, 0.62),
  };
}
async function applyTheme(manualOnly = false) {
  const themeToken = ++_themeApplySeq;
  const s = S();
  const root = document.documentElement.style;
  const keepArtwork = !manualOnly && s.artworkTheme && !!_currentArtworkSrc;
  const theme = s.theme === "custom" ? customTheme(s) : (SETTINGS.THEMES[s.theme] || SETTINGS.THEMES.dark);
  if (!keepArtwork) for (const [k, v] of Object.entries(theme)) root.setProperty(k, v);
  root.setProperty("--r", `${s.radius ?? 12}px`);
  root.setProperty("--topbar-pad", `${s.topbarPad ?? 13}px`);
  root.setProperty("--thumb-size", `${s.thumbSize ?? 12}px`);
  root.setProperty("--pb-size", `${s.pbPad ?? 17}px`);
  root.setProperty("--side-w", `${s.sideW ?? 268}px`);
  root.setProperty("--np-w", `${s.npW ?? 330}px`);
  document.body.classList.toggle("compact-top", !!s.compactTopbar);
  document.body.classList.toggle("pl-no-names", !!s.hidePlNames);
  applyIconOnly();
  // Custom slider-thumb image (the "pink dot"). Resolved to a data URL for local
  // paths, like the wallpaper, and applied as a CSS var used by every range thumb.
  applyThumbImage(s);
  // CSS `zoom` shifts the coordinate space of position:fixed elements and vw
  // units on the Android WebView (content ends up offset / cut off — the
  // "dezoom" bug). Use it on desktop only; mobile keeps a 1:1 viewport.
  const uiScale = Math.max(75, Math.min(150, Number(s.uiScale) || 100));
  root.setProperty("--ui-scale", String(uiScale / 100));
  document.body.style.zoom = IS_ANDROID ? "" : String(uiScale / 100);
  // CSS zoom scales every px-sized icon, glyph and panel, but it does not give
  // the body a correspondingly larger layout viewport. Compensate the canvas
  // so scaling up does not crop the player/drawers and scaling down actually
  // reveals more content instead of leaving an empty strip.
  document.body.style.width = IS_ANDROID ? "" : `${10000 / uiScale}%`;
  document.body.style.height = IS_ANDROID ? "" : `${10000 / uiScale}vh`;
  document.body.style.maxWidth = IS_ANDROID ? "" : "none";
  if (!keepArtwork) applyAccent();
  // Blur is capped: a >12px gaussian over a full-screen layer is the single most
  // expensive paint this app does, and combined with an un-promoted layer it was
  // what froze the whole desktop on weaker GPUs. The slider still goes to 40;
  // we just never push more than this into the compositor.
  root.setProperty("--app-bg-blur", `${Math.min(s.bgBlur ?? 18, 12)}px`);
  root.setProperty("--text-shadow-blur", `${Math.max(2, Math.min(18, Math.min(s.bgBlur ?? 18, 12) * 0.6))}px`);
  root.setProperty("--app-bg-dim", String(s.bgDim ?? 45));
  root.setProperty("--panel-alpha", String(s.panelAlpha ?? 85));
  root.setProperty("--artwork-transition-ms", `${SETTINGS.normalizeArtworkTransitionMs(s.artworkTransitionMs)}ms`);
  if (keepArtwork) {
    scheduleArtworkTheme(_currentArtworkSrc);
    return;
  }
  document.body.classList.remove("artwork-theme");
  let src = (s.bgImage || "").trim();
  if (src && !/^(https?:|data:)/.test(src)) {
    // Local file path → data URL via the backend (cached per path).
    if (_bgCachePath !== src) {
      // A heavy animated GIF is decoded, downscaled and re-encoded frame by
      // frame — seconds of work. Say so instead of looking frozen.
      const heavy = /\.gif$/i.test(src);
      if (heavy) flash("Preparing the background…");
      try { _bgCacheData = await invoke("read_image", { path: src }); _bgCachePath = src; }
      // Surface the REAL reason: a silent failure here is exactly why an
      // oversized image looked like "this format isn't supported".
      catch (e) { console.error("[bg]", e); _bgCacheData = ""; _bgCachePath = src; flash(`Background image: ${e}`); }
    }
    src = _bgCacheData;
  }
  if (themeToken !== _themeApplySeq) return;
  root.setProperty("--app-bg-image", src ? `url("${src}")` : "none");
  document.body.classList.toggle("has-bg", !!src);
  // Text/panel scheme on top of the wallpaper. "light" here = light SCHEME =
  // dark text (used only when the background actually reads bright). Manual
  // modes force it; "auto" samples the image but must judge what the eye truly
  // sees BEHIND the text — i.e. the wallpaper after the dim overlay AND under
  // the translucent panels — not the raw pixels (that was the old bug: a mid
  // pink averaged near the threshold while the dimmed/paneled result was dark).
  let light = false;
  if (src) {
    if (s.bgTextMode === "light") light = false;      // light text (dark scheme)
    else if (s.bgTextMode === "dark") light = true;   // dark text (light scheme)
    else {
      // Effective luminance the eye sees behind panel text: the dark panel
      // (#0a0a0f ≈ 0.04) drawn at panel-alpha over the wallpaper, which the dim
      // overlay has already darkened (brightness = 1 − dim). Sampling the raw
      // image ignored both and mis-picked the scheme on mid-tone wallpapers.
      const raw = await probeLuma(src);
      if (themeToken !== _themeApplySeq) return;
      const dim = Math.min(1, Math.max(0, (s.bgDim ?? 45) / 100));
      const alpha = Math.min(1, Math.max(0, (s.panelAlpha ?? 85) / 100));
      const eff = alpha * 0.04 + (1 - alpha) * (raw * (1 - dim));
      light = eff > 0.5;
    }
  }
  document.body.classList.toggle("bg-light", !!src && light);
}
const _lumaCache = new Map();
function probeLuma(src) {
  if (_lumaCache.has(src)) return Promise.resolve(_lumaCache.get(src));
  return new Promise(res => {
    const done = v => { _lumaCache.set(src, v); res(v); };
    const img = new Image();
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = c.height = 12;
        const g = c.getContext("2d");
        g.drawImage(img, 0, 0, 12, 12);
        const d = g.getImageData(0, 0, 12, 12).data;
        let l = 0;
        for (let i = 0; i < d.length; i += 4) l += 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
        done(l / (d.length / 4) / 255);
      } catch { done(0.2); } // cross-origin: assume dark
    };
    img.onerror = () => done(0.2);
    img.src = src;
  });
}
let _sliderThumbCache = { path: "", data: "" };
async function applyThumbImage(s) {
  const root = document.documentElement.style;
  let src = (s.sliderImage || "").trim();
  if (src && !/^(https?:|data:)/.test(src)) {
    if (_sliderThumbCache.path !== src) {
      try { _sliderThumbCache.data = await invoke("read_image", { path: src }); _sliderThumbCache.path = src; }
      catch { _sliderThumbCache.data = ""; _sliderThumbCache.path = src; }
    }
    src = _sliderThumbCache.data;
  }
  root.setProperty("--thumb-img", src ? `url("${src}")` : "none");
  document.body.classList.toggle("has-thumb", !!src);
}
function applySettings() {
  if (!S().artworkTheme) _artworkThemeState.cancel();
  applyTheme();
  applyUiPrefs();
  document.body.classList.toggle("compact", S().compactRows);
  document.body.classList.toggle("no-anim", !S().animations);
  document.body.classList.toggle("smooth", S().smoothScroll);
  normalize = S().normalizeDefault;
  invoke("set_agc", { on: normalize }).catch(() => {});
  shuffle = S().shuffleDefault; updateShuffleBtn();
  repeatMode = ["off", "all", "one"].includes(S().repeatDefault) ? S().repeatDefault : "off";
  updateRepeatBtn();
  // Sans PI usager : pas un if — .catch(() => {}) évite un rejet non trappé si
  // le backend refuse le volume (device non prêt / init audio KO, surtout Android).
  const v = clampVolumePercent(S().defaultVolume); $("#volume").value = v; $("#volumePct").value = String(Math.round(v)); $("#volume").style.setProperty("--fill", `${v}%`); invoke("set_volume", { level: volumeGainFromPercent(v) }).catch(() => {});
}
let _diagEntries = [];
function renderDiagnosticsPanel() {
  const host = $("#diagList");
  if (!host) return;
  const level = $("#diagLevel")?.value || "all";
  const component = ($("#diagComponent")?.value || "").trim().toLowerCase();
  const entries = _diagEntries.filter(entry =>
    (level === "all" || entry.level === level)
    && (!component || String(entry.component || "").toLowerCase().includes(component))
  );
  host.replaceChildren();
  if (!entries.length) {
    host.textContent = _diagEntries.length ? "No entries match these filters." : "No diagnostic entries yet.";
    return;
  }
  for (const entry of entries) {
    const line = document.createElement("span");
    line.className = `diag-line diag-${entry.level || "info"}`;
    const time = Number(entry.ts_ms) ? new Date(Number(entry.ts_ms)).toLocaleTimeString() : "--:--:--";
    line.textContent = `${time}  ${(entry.level || "info").toUpperCase().padEnd(5)}  ${entry.component || "app"}/${entry.event || "event"}  ${entry.detail || ""}`;
    host.append(line, "\n");
  }
}

async function loadDiagnosticsPanel() {
  const host = $("#diagList");
  if (!host) return;
  host.textContent = "Loading diagnostics…";
  try {
    _diagEntries = await diagnostics.tail(200);
    renderDiagnosticsPanel();
  } catch (error) {
    host.textContent = `Diagnostics unavailable: ${String(error).slice(0, 180)}`;
  }
}

function backupStatus(message, error = false) {
  const host = $("#setBackupStatus");
  if (!host) return;
  host.textContent = message;
  host.classList.toggle("is-error", error);
}

function currentBackup() {
  const { spotifyClientId: _spotifyId, spotifyClientSecret: _spotifySecret, ...portableSettings } = S();
  return createBackup({
    settings: portableSettings, playlists: PL.getPlaylists(), library: { folders, tracks: library },
    follows, plays, history: history2, online: Object.fromEntries(onlineIndex),
    blocked: [...blockedKeys], suppressed: [...suppressedSet], declined: [...dlDeclined],
  });
}

async function exportBackup() {
  if (!IS_NATIVE) { backupStatus("Backup export needs the Windows app.", true); return; }
  backupStatus("Choose where to save the backup…");
  try {
    const path = await T.core.invoke("plugin:dialog|save", { options: {
      title: "Export Music Player backup",
      defaultPath: `music-player-backup-${new Date().toISOString().slice(0, 10)}.json`,
      filters: [{ name: "Music Player backup", extensions: ["json"] }],
    } });
    if (!path) { backupStatus(""); return; }
    await invoke("backup_export", { path, data: JSON.stringify(currentBackup(), null, 2) });
    backupStatus(`Backup saved to ${path}`);
    flash("Backup exported");
  } catch (error) { backupStatus(`Export failed: ${error}`, true); }
}

async function importBackup() {
  if (!IS_NATIVE) { backupStatus("Backup import needs the Windows app.", true); return; }
  backupStatus("Choose a Music Player backup…");
  try {
    const path = await T.core.invoke("plugin:dialog|open", { options: {
      directory: false, multiple: false, title: "Import Music Player backup or music list",
      filters: [{ name: "Music Player JSON", extensions: ["json"] }],
    } });
    if (!path) { backupStatus(""); return; }
    const raw = await invoke("backup_import", { path });
    let backup;
    try { backup = parseBackup(raw); }
    catch (backupError) {
      // One unified Import action: full backups restore everything; legacy HDD
      // music lists are detected automatically and merged into one playlist.
      try { await importJsonMusicList(raw, path); return; }
      catch { throw backupError; }
    }
    const summary = backupSummary(backup);
    const confirmed = await askConfirm(
      "Replace current Music Player data?",
      `${summary.playlists} playlists · ${summary.tracks} library tracks · ${summary.follows} follows · ${summary.plays} tracks with stats. Audio files are not changed.`,
      "Import backup",
    );
    if (!confirmed) { backupStatus("Import cancelled."); return; }
    const data = backup.data;
    await SETTINGS.replaceSettings(data.settings);
    await PL.replacePlaylists(data.playlists);
    folders = Array.isArray(data.library.folders) ? data.library.folders : [];
    library = Array.isArray(data.library.tracks) ? data.library.tracks : [];
    _libraryLoadFailed = false;
    follows = data.follows;
    plays = data.plays;
    history2 = data.history;
    onlineIndex.clear();
    for (const [key, value] of Object.entries(data.online)) onlineIndex.set(key, value);
    blockedKeys = new Set(data.blocked);
    suppressedSet = new Set(data.suppressed);
    dlDeclined = new Set(data.declined);
    await Promise.all([
      saveLibrary({ strict: true }), saveOnline({ strict: true }), saveBlocked({ strict: true }),
      storeSave("follows", JSON.stringify(follows)), storeSave("plays", JSON.stringify(plays)),
      storeSave("history", JSON.stringify(history2)), storeSave("suppressed", JSON.stringify([...suppressedSet])),
      storeSave("declined", JSON.stringify([...dlDeclined])),
    ]);
    $("#settingsModal").hidden = true;
    applySettings();
    renderPlaylists();
    showLibrary();
    flash(`Backup imported · ${summary.playlists} playlists restored`);
  } catch (error) { backupStatus(`Import failed: ${error}`, true); }
}

function openSettings() {
  const s = S();
  $("#settingsBody").innerHTML = `
    <nav class="set-nav">
      <div class="set-nav-group">Customisation</div>
      <button class="set-tab set-tab-sub on" data-tab="interface">${ic(IC.list)}<span>Interface</span></button>
      <button class="set-tab set-tab-sub" data-tab="appearance">${ic(IC.image)}<span>Appearance</span></button>
      <button class="set-tab" data-tab="providers">${ic(IC.link)}<span>APIs &amp; Providers</span></button>
      <button class="set-tab" data-tab="lyrics">${ic(IC.list)}<span>Lyrics &amp; Sources</span></button>
      <button class="set-tab" data-tab="dependencies">${ic(IC.dl)}<span>Dependencies</span></button>
      <button class="set-tab" data-tab="disk">${ic(IC.folder)}<span>Disk</span></button>
      <button class="set-tab" data-tab="data">${ic(IC.save)}<span>Backup</span></button>
      <button class="set-tab" data-tab="system">${ic(IC.gear)}<span>System</span></button>
    </nav>
    <div class="set-panes">
    <section class="set-pane" data-pane="appearance">
    <div class="set-group"><div class="set-title">Theme</div>
      <div class="set-row"><label>Theme</label>
        <select id="setTheme" class="sel sm-sel wide">${Object.keys(SETTINGS.THEMES).map(k => `<option value="${k}" ${s.theme === k ? "selected" : ""}>${k[0].toUpperCase() + k.slice(1)}</option>`).join("")}<option value="custom" ${s.theme === "custom" ? "selected" : ""}>Custom</option></select></div>
      <div class="set-row"><label>Custom colors <span class="set-sub">(background · panels · text)</span></label>
        <span class="color-row">
          <input type="color" id="setCustBg" value="${s.customBg}" title="Window background">
          <input type="color" id="setCustPanel" value="${s.customPanel}" title="Panels">
          <input type="color" id="setCustText" value="${s.customText}" title="Text">
        </span></div>
      <div class="set-row"><label>Corner radius</label><input type="range" id="setRadius" min="0" max="22" value="${s.radius}"></div>
      <div class="set-row" ${IS_ANDROID ? "hidden" : ""}><label>UI scale <span class="set-sub">(entire application)</span></label><span class="ui-scale-control"><input type="range" id="setScale" min="75" max="150" value="${s.uiScale}"><output id="setScaleValue">${s.uiScale}%</output></span></div>
      <div class="set-row"><label>Accent color</label>
        <div class="swatches">${Object.entries(SETTINGS.ACCENTS).map(([k, v]) => `<button class="swatch ${s.accent === k ? "on" : ""}" data-accent="${k}" style="background:${v[0]};color:${v[0]}" title="${k}"></button>`).join("")}</div></div>
      <div class="set-row"><label>Custom accent <span class="set-sub">(normal · hover)</span></label>
        <span class="color-row">
          <input type="color" id="setAccA" value="${s.customAccentA}" title="Accent">
          <input type="color" id="setAccB" value="${s.customAccentB}" title="Accent (hover / highlight)">
        </span></div>
      <div class="set-row"><label>Background image</label>
        <span class="dir-pick">
          <input type="text" id="setBgImg" class="text-in" placeholder="none — URL or file" value="${esc(s.bgImage)}">
          <button id="setBgPick" class="btn-line sm" title="Pick an image">${ic(IC.image)}</button>
          <button id="setBgClear" class="btn-line sm" title="Remove background">${IC.x}</button>
        </span></div>
      <div class="set-row"><label>Match background and colors to current artwork <span class="set-sub">Fills the window by cropping when needed; never stretches the cover.</span></label><input type="checkbox" id="setArtworkTheme" ${s.artworkTheme ? "checked" : ""}></div>
      <div class="set-row"><label>Artwork transition <span class="set-sub">(0–5000 ms)</span></label>
        <span class="transition-duration-control"><input type="range" id="setArtworkTransition" min="0" max="5000" step="50" value="${SETTINGS.normalizeArtworkTransitionMs(s.artworkTransitionMs)}"><input type="number" id="setArtworkTransitionNumber" class="num-in" min="0" max="5000" step="50" value="${SETTINGS.normalizeArtworkTransitionMs(s.artworkTransitionMs)}"><span>ms</span></span></div>
      <div class="set-row"><label>Background blur</label><input type="range" id="setBgBlur" min="0" max="40" value="${s.bgBlur}"></div>
      <div class="set-row"><label>Background darkness</label><input type="range" id="setBgDim" min="0" max="90" value="${s.bgDim}"></div>
      <div class="set-row"><label>Text on wallpaper</label>
        <select id="setBgText" class="sel sm-sel wide">
          <option value="auto" ${s.bgTextMode === "auto" ? "selected" : ""}>Auto (detect)</option>
          <option value="light" ${s.bgTextMode === "light" ? "selected" : ""}>Light text</option>
          <option value="dark" ${s.bgTextMode === "dark" ? "selected" : ""}>Dark text</option>
        </select></div>
      <div class="set-row"><label>Panel opacity</label><input type="range" id="setPanelA" min="35" max="100" value="${s.panelAlpha}"></div>
      <div class="set-hint">Blur / darkness / opacity apply live when a background image is set — mix them with any theme + accent.</div>
    </div>
    <div class="set-group"><div class="set-title">Playlist visuals</div>
      <div class="set-hint">Give each playlist a Discord-style banner, custom cover and indicators, choose first/last-track cover sync, and control image opacity.</div>
      <div class="playlist-visual-settings">${PL.getPlaylists().length ? PL.getPlaylists().map(playlist =>
        `<button class="playlist-visual-setting" data-pl-visual-settings="${esc(playlist.id)}"><span class="pl-cover" data-settings-cover="${esc(playlist.id)}">${IC.note}</span><span><b>${esc(playlist.name)}</b><small>${esc(playlistCoverMode(playlist))} cover · ${Number(playlist.imageOpacity) || 100}% opacity</small></span>${ic(IC.pencil)}</button>`
      ).join("") : `<div class="set-hint">Create a playlist to customise its visuals.</div>`}</div>
    </div>
    <div class="set-group"><div class="set-title">Top bar &amp; sliders</div>
      <div class="set-row"><label>Compact top bar</label><input type="checkbox" id="setCompactTop" ${s.compactTopbar ? "checked" : ""}></div>
      <div class="set-row"><label>Top bar height</label><input type="range" id="setTopPad" min="4" max="22" value="${s.topbarPad ?? 13}"></div>
      <div class="set-row"><label>Player icon size</label><input type="range" id="setPbPad" min="13" max="24" value="${s.pbPad ?? 17}"></div>
      <div class="set-row"><label>Slider knob size</label><input type="range" id="setThumbSize" min="8" max="28" value="${s.thumbSize ?? 12}"></div>
      <div class="set-row"><label>Slider knob image <span class="set-sub">(the “dot” on volume / seek)</span></label>
        <span class="dir-pick">
          <input type="text" id="setThumbImg" class="text-in" placeholder="none — URL or file" value="${esc(s.sliderImage)}">
          <button id="setThumbPick" class="btn-line sm" title="Pick an image">${ic(IC.image)}</button>
          <button id="setThumbClear" class="btn-line sm" title="Remove">${IC.x}</button>
        </span></div>
      <div class="set-hint">Put any image on the slider knob — a face, a logo, an emoji screenshot… Square images look best.</div>
    </div>
    </section>
    <section class="set-pane on" data-pane="interface">
    <div class="set-group"><div class="set-title">Interface</div>
      <div class="set-title set-title-sub">Navigation visibility</div>
      <div class="set-row"><label>Recent tab</label><input type="checkbox" id="setUiNavHistory" ${s.uiNavHistory !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Stats tab</label><input type="checkbox" id="setUiNavStats" ${s.uiNavStats !== false ? "checked" : ""}></div>
      <div class="set-row"><label>YouTube tab</label><input type="checkbox" id="setUiNavYtFeed" ${s.uiNavYtFeed !== false ? "checked" : ""}></div>
      <div class="set-title set-title-sub">Player visibility</div>
      <div class="set-row"><label>Shuffle button</label><input type="checkbox" id="setUiPlayerShuffle" ${s.uiPlayerShuffle !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Repeat button</label><input type="checkbox" id="setUiPlayerRepeat" ${s.uiPlayerRepeat !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Volume control</label><input type="checkbox" id="setUiPlayerVolume" ${s.uiPlayerVolume !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Song progress + percentage</label><input type="checkbox" id="setUiPlayerProgress" ${s.uiPlayerProgress !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Current-track information</label><input type="checkbox" id="setUiPlayerNow" ${s.uiPlayerNow !== false ? "checked" : ""}></div>
      <div class="set-title set-title-sub">Layout arrangement</div>
      <div class="set-row"><label>Layout preset</label>
        <select id="setUiLayout" class="sel sm-sel wide">
          <option value="balanced" ${(s.uiLayout || "balanced") === "balanced" ? "selected" : ""}>Balanced</option>
          <option value="focus" ${s.uiLayout === "focus" ? "selected" : ""}>Focus — library first</option>
          <option value="compact" ${s.uiLayout === "compact" ? "selected" : ""}>Compact — tighter panels</option>
        </select></div>
      <div class="set-row"><label>Sources section</label><input type="checkbox" id="setUiSources" ${s.uiSources ? "checked" : ""}></div>
      <div class="set-row"><label>“Add folder” buttons</label><input type="checkbox" id="setUiSrcBtns" ${s.uiSrcButtons ? "checked" : ""}></div>
      <div class="set-row"><label>Playlists section</label><input type="checkbox" id="setUiPlaylists" ${s.uiPlaylists ? "checked" : ""}></div>
      <div class="set-row"><label>Import button</label><input type="checkbox" id="setUiImport" ${s.uiImportBtn !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Sort selector</label><input type="checkbox" id="setUiSort" ${s.uiSortSel ? "checked" : ""}></div>
      <div class="set-row"><label>Dock the “Now playing / Up next” panel</label><input type="checkbox" id="setUiDock" ${s.npDocked ? "checked" : ""}></div>
      <div class="set-row"><label>Button labels</label>
        <select id="setIconOnly" class="sel sm-sel wide">
          <option value="auto"${s.iconOnly === "auto" ? " selected" : ""}>Adaptive — drop labels when the row is tight</option>
          <option value="always"${s.iconOnly === "always" ? " selected" : ""}>Icons only</option>
          <option value="never"${s.iconOnly === "never" ? " selected" : ""}>Always show labels</option>
        </select></div>
      <div class="set-row"><label>Playlist names in the sidebar</label><input type="checkbox" id="setPlNames" ${s.hidePlNames ? "" : "checked"}></div>
      <div class="set-row"><label>Album column</label><input type="checkbox" id="setColAlbum" ${s.colAlbum !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Duration column</label><input type="checkbox" id="setColDur" ${s.colDur !== false ? "checked" : ""}></div>
      <div class="set-row"><label>Default sort</label>
        <select id="setDefSort" class="sel sm-sel wide">
          ${["default","title","title-desc","artist","album","dur","dur-desc"].map(m => `<option value="${m}"${s.sortMode === m ? " selected" : ""}>${m === "default" ? "Smart (current order)" : m.replace("-", " (") + (m.includes("-") ? ")" : "")}</option>`).join("")}
        </select></div>
      <div class="set-hint">Each visibility switch applies immediately. Layout presets only change placement and density; you can still hide individual sections and columns below.</div>
      <div class="set-hint">Adaptive keeps labels while they fit and falls back to icons when the panel gets narrow. Every icon keeps its tooltip.</div>
    </div>
    <div class="set-group"><div class="set-title">Performance</div>
      <div class="set-hint">Turn these off on a slower machine or to save battery — the app stays fully functional.</div>
      <div class="set-row"><label>Smooth scrolling</label><input type="checkbox" id="setSmooth" ${s.smoothScroll ? "checked" : ""}></div>
      <div class="set-hint">Uses the browser's controlled native smoothing for keyboard and programmatic navigation. Mouse-wheel scrolling stays direct and precise.</div>
      <div class="set-row"><label>Interface animations</label><input type="checkbox" id="setAnim" ${s.animations ? "checked" : ""}></div>
      <div class="set-row"><label>Album artwork</label><input type="checkbox" id="setArt" ${s.showArt ? "checked" : ""}></div>
      <div class="set-row"><label>Compact rows (denser lists)</label><input type="checkbox" id="setCompact" ${s.compactRows ? "checked" : ""}></div>
      <div class="set-row"><label>Preload next track (gapless)</label><input type="checkbox" id="setPreload" ${s.preloadNext ? "checked" : ""}></div>
    </div>
    <div class="set-group"><div class="set-title">Playback</div>
      <div class="set-row"><label for="setContinueLib">Keep playing from your library</label><input type="checkbox" id="setContinueLib" ${s.continueWithLibrary ? "checked" : ""}></div>
      <div class="set-hint">When a playlist, a search or any other list ends, songs from your library follow, one at a time: at random with shuffle on, otherwise in library order. Repeat keeps priority.</div>
    </div>
    <div class="set-group"><div class="set-title">Track list</div>
      <div class="set-row"><label for="setTrackClick">Play a track with</label><select id="setTrackClick" class="sel sm-sel wide"><option value="single" ${s.trackClick !== "double" ? "selected" : ""}>One click</option><option value="double" ${s.trackClick === "double" ? "selected" : ""}>Double-click</option></select></div>
      <div class="set-hint">Ctrl+click and Shift+click still select several tracks; right-click opens the track menu.</div>
    </div>
    </section>
    <section class="set-pane" data-pane="providers">
    <div class="set-group"><div class="set-title">Spotify API</div>
      <div class="set-hint">Optional credentials enable the official Spotify API for complete playlist and album imports. They stay on this device and the secret is excluded from exported backups.</div>
      <div class="set-row provider-secret-row"><label for="setSpotifyId">Client ID</label>
        <span class="secret-field"><input type="password" id="setSpotifyId" class="text-in" autocomplete="off" spellcheck="false" value="${esc(s.spotifyClientId || "")}"><button type="button" class="btn-line sm" data-reveal="setSpotifyId">Show</button></span></div>
      <div class="set-row provider-secret-row"><label for="setSpotifySecret">Client Secret</label>
        <span class="secret-field"><input type="password" id="setSpotifySecret" class="text-in" autocomplete="off" spellcheck="false" value="${esc(s.spotifyClientSecret || "")}"><button type="button" class="btn-line sm" data-reveal="setSpotifySecret">Show</button></span></div>
      <details class="provider-guide"><summary>How to get Spotify credentials</summary><ol>
        <li>Open the <a href="https://developer.spotify.com/dashboard" target="_blank" rel="noreferrer">Spotify Developer Dashboard</a> and sign in.</li>
        <li>Select <b>Create app</b>, enter any app name and description, then accept the terms.</li>
        <li>Open the app's <b>Settings</b> and copy its Client ID.</li>
        <li>Select <b>View client secret</b>, copy it here, then save by leaving the field.</li>
      </ol></details>
    </div>
    <div class="set-group"><div class="set-title">Discord Rich Presence</div>
      <div class="set-hint">Shows the current track as “Listening to …” on your Discord profile, with its artwork and a progress bar. Works with the Discord app, Vesktop and arRPC.</div>
      <div class="set-row"><label for="setRpc">Show on Discord</label><input type="checkbox" id="setRpc" ${s.rpcEnabled ? "checked" : ""}></div>
      <div class="set-row provider-secret-row"><label for="setRpcId">Application ID</label>
        <span class="secret-field"><input type="text" id="setRpcId" class="text-in" inputmode="numeric" autocomplete="off" spellcheck="false" placeholder="17–20 digits" value="${esc(s.rpcClientId || "")}"><button type="button" class="btn-line sm" id="setRpcTest">Test</button></span></div>
      <div class="set-row"><label for="setRpcTarget">Discord app</label><select id="setRpcTarget" class="sel sm-sel wide">${[["auto", "Automatic (regular Discord first)"], ["discord", "Discord"], ["ptb", "Discord PTB"], ["canary", "Discord Canary"], ["all", "Every running Discord"]].map(([value, label]) => `<option value="${value}" ${(s.rpcTarget || "auto") === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
      <div class="set-hint">Each Discord app (regular, PTB, Canary) can be signed in to a different account: choose the one your presence should appear on. Test lists what is running.</div>
      <div class="set-row"><label for="setRpcDelay">Wait before showing a new track <span class="set-sub">(seconds · 0–60)</span></label><input type="number" id="setRpcDelay" class="num-in" min="0" max="60" step="1" value="${Math.max(0, Number(s.rpcDelay) || 0)}"></div>
      <div class="set-row"><label for="setRpcPause">Remove after pausing <span class="set-sub">(seconds · 0 = at once)</span></label><input type="number" id="setRpcPause" class="num-in" min="0" max="3600" step="5" value="${Math.max(0, Number(s.rpcPauseClear) || 0)}"></div>
      <div class="set-hint" id="setRpcStatus">${s.rpcClientId ? "Press Test to check the connection with Discord." : "Enter your Application ID, then press Test."}</div>
      <details class="provider-guide"><summary>How to get an Application ID</summary><ol>
        <li>Open the <a href="https://discord.com/developers/applications" target="_blank" rel="noreferrer">Discord Developer Portal</a> and sign in.</li>
        <li>Select <b>New Application</b> and give it the name Discord should show (for example “Music Player”).</li>
        <li>On <b>General Information</b>, copy the <b>Application ID</b> and paste it here.</li>
        <li>Tick <b>Show on Discord</b>, keep Discord open, then press <b>Test</b>.</li>
      </ol></details>
    </div>
    <div class="set-group"><div class="set-title">yt-dlp</div>
      <div class="set-hint">Optional Windows provider for search, streaming and audio extraction. The built-in engine remains the automatic fallback.</div>
      ${IS_ANDROID ? `<div class="set-hint">yt-dlp configuration is desktop-only.</div>` : `<div class="set-row"><label for="setYtPath">Binary path</label>
        <span class="dir-pick">
          <input type="text" id="setYtPath" class="text-in" placeholder="auto-detect" value="${esc(s.ytdlpPath)}">
          <button id="setYtPick" class="btn-line sm" title="Pick the binary">${ic(IC.folder)}</button>
          <button id="setYtTest" class="btn-line sm" title="Test">${ic(IC.check)} Test</button>
          <button id="setYtInstall" class="btn-line sm" title="Download yt-dlp automatically">${ic(IC.upload)} Install</button>
        </span></div>
      <div class="set-hint" id="setYtStatus">Empty = automatic detection. Test validates the binary and all custom arguments.</div>
      <div class="set-row"><label for="setCookies">Cookies from browser</label>
        <select id="setCookies" class="sel sm-sel wide">${["", "firefox", "chrome", "chromium", "brave", "edge", "opera", "vivaldi"].map(b => `<option value="${b}" ${s.cookiesBrowser === b ? "selected" : ""}>${b || "None"}</option>`).join("")}</select></div>
      <div class="set-row"><label for="setDlQuality">MP3 extraction quality</label><select id="setDlQuality" class="sel sm-sel wide">${["best", "320", "256", "192", "128"].map(q => `<option value="${q}" ${s.downloadQuality === q ? "selected" : ""}>${q === "best" ? "Best available" : `${q} kbps`}</option>`).join("")}</select></div>
      <div class="set-row"><label for="setDlConcurrency">Concurrent downloads</label><select id="setDlConcurrency" class="sel sm-sel wide">${[1, 2, 3, 4].map(n => `<option value="${n}" ${Number(s.dlConcurrency) === n ? "selected" : ""}>${n}</option>`).join("")}</select></div>
      <div class="set-row provider-args-row"><label for="setYtArgs">Custom download arguments <span class="set-sub">(safe options only)</span></label><input type="text" id="setYtArgs" class="text-in provider-args" placeholder="--sleep-interval 1 --limit-rate 5M" value="${esc(s.ytdlpArgs || "")}"></div>
      <div class="set-hint">Arguments that can execute commands, redirect files, expose cookies or replace the app's output/progress protocol are rejected.</div>`}
    </div>
    </section>
    <section class="set-pane" data-pane="lyrics">
    <div class="set-group"><div class="set-title">Subtitles &amp; lyrics</div>
      <div class="set-hint">Automatic lookup is off by default. Manual lookup remains available from the Now Playing panel and each track menu.</div>
      <div class="set-row"><label>Search automatically when tracks start or are added</label><input type="checkbox" id="setAutoLyrics" ${s.autoLyrics ? "checked" : ""}></div>
      <div class="set-row"><label>Save found lyrics locally <span class="set-sub">(.lrc, .vtt or .txt)</span></label><input type="checkbox" id="setLyricsSave" ${s.lyricsSaveLocal ? "checked" : ""}></div>
      <div class="set-row"><label>Language mode</label><select id="setLyricsMode" class="sel sm-sel wide"><option value="original" ${s.lyricsLanguageMode !== "custom" ? "selected" : ""}>Original language</option><option value="custom" ${s.lyricsLanguageMode === "custom" ? "selected" : ""}>Preferred language</option></select></div>
      <div class="set-row"><label>Preferred language</label><select id="setLyricsLanguage" class="sel sm-sel wide">${[["fr","Français"],["en","English"],["es","Español"],["de","Deutsch"],["it","Italiano"],["pt","Português"],["ja","日本語"],["ko","한국어"],["zh","中文"]].map(([value,label]) => `<option value="${value}" ${s.lyricsLanguage === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
      <div class="set-row"><label>YouTube captions</label><input type="checkbox" id="setLyricsYoutube" ${s.lyricsYoutubeCaptions !== false ? "checked" : ""}></div>
      <div class="set-row"><label>LRCLIB fallback</label><input type="checkbox" id="setLyricsLrclib" ${s.lyricsLrclib !== false ? "checked" : ""}></div>
      <div class="set-hint">YouTube captions are preferred when present. LRCLIB supplies synchronized or plain lyrics without requiring an account. Providers that do not legally expose full lyrics are not scraped.</div>
    </div>
    <div class="set-group"><div class="set-title">Unavailable source recovery</div>
      <div class="set-row"><label>Search strict public alternatives automatically</label><input type="checkbox" id="setAutoAlternatives" ${s.autoAlternativeSources ? "checked" : ""}></div>
      <div class="set-hint">Matches must have the same title/artist and be within two seconds of the original duration. This only replaces an unavailable item with a public source; it does not bypass Premium, DRM, regional controls or paywalls.</div>
    </div>
    </section>
    <section class="set-pane" data-pane="dependencies">
    <div class="set-group"><div class="set-title">Media dependencies</div>
      <div class="set-hint">Live status for yt-dlp, FFmpeg and FFprobe. Installations stay in Music Player's private app folder and never modify the system PATH.</div>
      <div id="dependencyList" class="dependency-grid"><div class="dependency-loading">Open this tab to check installed tools.</div></div>
      <div class="dependency-toolbar">
        <button id="dependencyRefresh" class="btn-line sm">${ic(IC.refresh)} Refresh</button>
        <button id="dependencyInstallAll" data-dependency-all="dependencyList" class="btn sm">${ic(IC.dl)} Install / repair all</button>
      </div>
      <div id="dependencyStatus" class="set-hint" aria-live="polite"></div>
      <div class="set-hint" data-dependency-managed></div>
    </div>
    <div class="set-group"><div class="set-title">Automatic maintenance</div>
      <div class="set-row"><label>Check dependencies when Music Player starts</label><input type="checkbox" id="setDepCheck" ${s.dependencyCheckOnLaunch ? "checked" : ""}></div>
      <div class="set-row"><label>Automatically download missing dependencies</label><input type="checkbox" id="setDepAuto" ${s.autoInstallDependencies ? "checked" : ""}></div>
      <div class="set-hint">Automatic repair runs only when a required tool is missing. It never replaces a working system tool.</div>
    </div>
    </section>
    <section class="set-pane" data-pane="disk">
    <div class="set-group"><div class="set-title">Disk storage</div>
      <div class="set-row"><label>Root MP3 folder</label>
        <span class="dir-pick">
          <input type="text" id="setDlDir" class="text-in" placeholder="Music\\MusicPlayer" value="${esc(s.downloadDir)}">
          <button id="setDlPick" class="btn-line sm" title="Choose a folder (any disk)">${ic(IC.folder)}</button>
        </span></div>
      <div class="set-row"><label>Shared tracks folder</label>
        <span class="dir-pick">
          <input type="text" id="setSharedDir" class="text-in" placeholder="Optional · shared_tracks" value="${esc(s.sharedTracksDir || "")}">
          <button id="setSharedPick" class="btn-line sm" title="Choose the shared-tracks folder">${ic(IC.folder)}</button>
        </span></div>
      <div class="set-row"><label>Tracks used by several playlists <span class="set-sub">(${sharedLocalFiles().length})</span></label><button id="setSharedMove" class="btn-line sm" ${!s.sharedTracksDir || !sharedLocalFiles().length ? "disabled" : ""}>${ic(IC.folder)} Organize shared tracks</button></div>
      <div class="set-hint">Several playlists point to one physical file. New shared titles use this folder; Organize moves existing shared files and updates every playlist reference.</div>
      <div class="set-row"><label>Storage cap <span class="set-sub">(max MB of audio per source folder · 0 = unlimited)</span></label><input type="number" id="setStorageCap" class="num-in" min="0" max="1000000" step="500" value="${s.storageCapMb ?? 0}"></div>
      <div class="set-row"><label>Tick “Save locally” by default when importing</label><input type="checkbox" id="setAutoSave" ${s.autoSaveImports ? "checked" : ""}></div>
      <div class="set-hint">Empty root = <b>Music\\MusicPlayer</b> in your user folder. Save locally always asks for a playlist folder when none is configured.</div>
    </div>
    <div class="set-group"><div class="set-title">Playlist folders</div>
      <div class="disk-playlists">${PL.getPlaylists().length ? PL.getPlaylists().map(playlist => `<div class="disk-playlist-row"><span><b>${esc(playlist.name)}</b><small>${esc(playlist.downloadDir || s.downloadDir || "Default MP3 folder")}</small></span><span class="dir-pick"><button class="btn-line sm" data-disk-folder="${playlist.id}">${ic(IC.folder)} Folder</button><button class="btn-line sm" data-disk-move="${playlist.id}" ${playlist.paths.some(localFileFor) ? "" : "disabled"}>Move files</button></span></div>`).join("") : `<div class="set-hint">No playlist yet.</div>`}</div>
    </div>
    </section>
    <section class="set-pane" data-pane="data">
    <div class="set-group data-transfer-card"><div class="set-title">Your Music Player data</div>
      <div class="set-hint">One portable JSON contains settings, the complete music list, playlists, library metadata, follows, history, statistics and online-track metadata. Import also detects legacy music-list JSON automatically. Audio files are never copied.</div>
      <div class="data-transfer-actions paired-actions">
        <button id="setBackupExport" class="btn">${ic(IC.upload)} Export backup</button>
        <button id="setBackupImport" class="btn-line">${ic(IC.dl)} Import backup</button>
      </div>
      <div id="setBackupStatus" class="set-hint" aria-live="polite"></div>
    </div>
    </section>
    <section class="set-pane" data-pane="system">
    ${IS_ANDROID ? "" : `<div class="set-group"><div class="set-title">Startup</div>
      <div class="set-row"><label>Launch at login</label><input type="checkbox" id="setBoot" ${s.startOnBoot ? "checked" : ""} ${IS_NATIVE ? "" : "disabled"}></div>
      <div class="set-hint">Start Music Player automatically when you sign in to Windows.${IS_NATIVE ? "" : " <b>Needs the native app.</b>"}</div>
    </div>`}
    <div class="set-group"><div class="set-title">Updates</div>
      <div class="set-row"><label>When a new version is available</label>
        <select id="setUpdMode" class="sel sm-sel wide">
          <option value="auto" ${s.updateMode === "auto" ? "selected" : ""}>Automatic</option>
          <option value="ask" ${s.updateMode === "ask" ? "selected" : ""}>Notify me for instant updates</option>
          <option value="off" ${s.updateMode === "off" ? "selected" : ""}>Don't check</option>
        </select></div>
      <div class="set-hint">Versions that need a reinstall are always hands-off unless checking is off: the installer downloads in the background and starts on its own${IS_ANDROID ? ", then Android shows its own install prompt" : ""}. Only instant updates follow the setting above, because applying one reloads the app. Checks happen at startup and when this panel opens — never mid-playback.</div>
      <div class="set-row"><label>Version <b id="setCurVer">…</b></label>
        <span class="dir-pick">
          <button id="setUpdCheck" class="btn-line sm">${ic(IC.refresh)} Check now</button>
          <button id="updateBtn" class="btn-line sm" hidden>${ic(IC.dl)} Update</button>
        </span></div>
      <div class="set-hint" id="setUpdStatus" aria-live="polite" hidden></div>
      <div class="set-hint" id="setAudioInfo">Audio output: checking…</div>
      <div class="set-hint" id="setEngineInfo"></div>
      <div class="set-hint" id="setUpdHint">${IS_ANDROID
        ? "Automatic: instant updates apply on launch, and new APKs download themselves — Android only asks you to tap Install (that prompt can't be skipped). Notify me: shows an Update button instead. Android and desktop versions update independently."
        : "Automatic: instant updates apply on launch, and new installers download and run themselves. Notify me: shows an Update button instead."}</div>
    </div>
    <div class="set-group"><div class="set-title">Diagnostics</div>
      <div class="set-hint">Recent application events are stored locally, with secrets removed. Nothing is uploaded automatically.</div>
      <div class="diag-toolbar">
        <select id="diagLevel" class="sel sm-sel" aria-label="Diagnostic level">
          <option value="all">All levels</option><option value="error">Errors</option><option value="warn">Warnings</option><option value="info">Info</option><option value="debug">Debug</option>
        </select>
        <input id="diagComponent" class="text-in" type="search" placeholder="Filter component" aria-label="Filter diagnostic component">
        <button id="diagRefresh" class="btn-line sm" type="button">${ic(IC.refresh)} Refresh</button>
        <button id="diagExport" class="btn-line sm" type="button">${ic(IC.dl)} Export</button>
        <button id="diagClear" class="btn-line sm" type="button">${ic(IC.x)} Clear</button>
      </div>
      <pre id="diagList" class="diag-list" tabindex="0" aria-live="polite">Open the System tab or press Refresh to load diagnostics.</pre>
    </div>
    <div class="set-actions"><button id="setReset" class="btn-line">${ic(IC.undo)} Reset to defaults</button></div>
    </section>
    </div>`;
  const body = $("#settingsBody");
  // Tab navigation: show one category pane at a time (all IDs stay in the DOM so
  // every field handler below still binds regardless of the active tab).
  body.querySelectorAll(".set-tab").forEach(tab => tab.addEventListener("click", () => {
    const name = tab.dataset.tab;
    body.querySelectorAll(".set-tab").forEach(x => x.classList.toggle("on", x === tab));
    body.querySelectorAll(".set-pane").forEach(p => p.classList.toggle("on", p.dataset.pane === name));
    body.querySelector(".set-panes").scrollTop = 0;
    if (name === "system") loadDiagnosticsPanel();
    if (name === "dependencies") loadDependencyStatus();
  }));
  // "Launch at login": the autostart plugin owns the real OS state — reflect it
  // on open, and flip it (with rollback on failure) when the box is toggled.
  // Desktop only — the plugin isn't compiled on Android (no #setBoot there).
  if (IS_NATIVE && $("#setBoot")) {
    T.core.invoke("plugin:autostart|is_enabled").then(on => {
      const el = $("#setBoot"); if (el) el.checked = !!on;
      if (!!on !== S().startOnBoot) SETTINGS.setSetting("startOnBoot", !!on);
    }).catch(e => console.error("[autostart] is_enabled", e));
    $("#setBoot").addEventListener("change", async e => {
      const on = e.target.checked;
      try {
        await T.core.invoke(on ? "plugin:autostart|enable" : "plugin:autostart|disable");
        SETTINGS.setSetting("startOnBoot", on);
        flash(on ? "Music Player will launch at login" : "Launch at login disabled");
      } catch (err) {
        console.error("[autostart]", err);
        e.target.checked = !on;
        flash("Couldn't change the startup setting");
      }
    });
  }
  body.querySelectorAll("[data-pl-visual-settings]").forEach(button => button.addEventListener("click", () => openPlaylistVisuals(button.dataset.plVisualSettings)));
  body.querySelectorAll("[data-settings-cover]").forEach(el => {
    const playlist = PL.getPlaylists().find(item => item.id === el.dataset.settingsCover);
    void plCoverInto(el, playlist);
  });
  body.querySelectorAll("[data-accent]").forEach(b => b.addEventListener("click", () => { SETTINGS.setSetting("accent", b.dataset.accent); applyAccent(); body.querySelectorAll(".swatch").forEach(x => x.classList.toggle("on", x === b)); }));
  $("#setBackupExport")?.addEventListener("click", exportBackup);
  $("#setBackupImport")?.addEventListener("click", importBackup);
  body.querySelectorAll("[data-disk-folder]").forEach(button => button.addEventListener("click", async () => {
    if (await choosePlaylistDirectory(button.dataset.diskFolder)) openSettings();
  }));
  body.querySelectorAll("[data-disk-move]").forEach(button => button.addEventListener("click", () => {
    const playlist = PL.getPlaylists().find(item => item.id === button.dataset.diskMove);
    if (playlist) void moveLocalFiles(playlist.paths, playlist.id);
  }));
  $("#setTheme").addEventListener("change", e => { SETTINGS.setSetting("theme", e.target.value); applyTheme(); });
  for (const [id, key] of [["setCustBg", "customBg"], ["setCustPanel", "customPanel"], ["setCustText", "customText"]]) {
    $("#" + id).addEventListener("input", e => {
      SETTINGS.setSetting(key, e.target.value);
      if (S().theme !== "custom") { SETTINGS.setSetting("theme", "custom"); $("#setTheme").value = "custom"; }
      applyTheme();
    });
  }
  $("#setRadius").addEventListener("input", e => { SETTINGS.setSetting("radius", Number(e.target.value)); applyTheme(); });
  $("#setScale").addEventListener("input", e => { SETTINGS.setSetting("uiScale", Number(e.target.value)); $("#setScaleValue").textContent = `${e.target.value}%`; applyTheme(); });
  $("#setBgImg").addEventListener("change", e => { SETTINGS.setSetting("bgImage", e.target.value.trim()); applyTheme(); });
  $("#setBgPick").addEventListener("click", async () => {
    try {
      const p = await T.core.invoke("plugin:dialog|open", { options: { directory: false, multiple: false, title: "Choose a background image", filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] } });
      if (p) { SETTINGS.setSetting("bgImage", p); $("#setBgImg").value = p; applyTheme(); }
    } catch (e) { console.error("[bg pick]", e); }
  });
  $("#setBgClear").addEventListener("click", () => { SETTINGS.setSetting("bgImage", ""); $("#setBgImg").value = ""; applyTheme(); });
  $("#setArtworkTheme").addEventListener("change", e => {
    SETTINGS.setSetting("artworkTheme", e.target.checked);
    if (e.target.checked) scheduleArtworkTheme(_currentArtworkSrc);
    else _artworkThemeState.use("").catch(error => console.error("[theme] restore", error));
  });
  const updateArtworkTransition = value => {
    const ms = SETTINGS.normalizeArtworkTransitionMs(value);
    SETTINGS.setSetting("artworkTransitionMs", ms);
    $("#setArtworkTransition").value = String(ms);
    $("#setArtworkTransitionNumber").value = String(ms);
    document.documentElement.style.setProperty("--artwork-transition-ms", `${ms}ms`);
  };
  $("#setArtworkTransition").addEventListener("input", e => updateArtworkTransition(e.target.value));
  $("#setArtworkTransitionNumber").addEventListener("change", e => updateArtworkTransition(e.target.value));
  $("#setBgBlur").addEventListener("input", e => { SETTINGS.setSetting("bgBlur", Number(e.target.value)); applyTheme(); });
  $("#setBgDim").addEventListener("input", e => { SETTINGS.setSetting("bgDim", Number(e.target.value)); applyTheme(); });
  $("#setPanelA").addEventListener("input", e => { SETTINGS.setSetting("panelAlpha", Number(e.target.value)); applyTheme(); });
  $("#setBgText").addEventListener("change", e => { SETTINGS.setSetting("bgTextMode", e.target.value); applyTheme(); });
  for (const [id, key] of [
    ["setUiSources", "uiSources"], ["setUiSrcBtns", "uiSrcButtons"], ["setUiPlaylists", "uiPlaylists"],
    ["setUiImport", "uiImportBtn"], ["setUiSort", "uiSortSel"], ["setUiDock", "npDocked"],
    ["setUiNavHistory", "uiNavHistory"], ["setUiNavStats", "uiNavStats"], ["setUiNavYtFeed", "uiNavYtFeed"],
    ["setUiPlayerShuffle", "uiPlayerShuffle"], ["setUiPlayerRepeat", "uiPlayerRepeat"],
    ["setUiPlayerVolume", "uiPlayerVolume"], ["setUiPlayerProgress", "uiPlayerProgress"], ["setUiPlayerNow", "uiPlayerNow"],
  ]) {
    $("#" + id).addEventListener("change", e => { SETTINGS.setSetting(key, e.target.checked); applyUiPrefs(); });
  }
  $("#setUiLayout")?.addEventListener("change", e => { SETTINGS.setSetting("uiLayout", e.target.value); applyUiPrefs(); });
  $("#setArt").addEventListener("change", e => { SETTINGS.setSetting("showArt", e.target.checked); refreshView(); });
  $("#setCompact").addEventListener("change", e => { SETTINGS.setSetting("compactRows", e.target.checked); document.body.classList.toggle("compact", e.target.checked); });
  $("#setAnim").addEventListener("change", e => { SETTINGS.setSetting("animations", e.target.checked); document.body.classList.toggle("no-anim", !e.target.checked); });
  $("#setSmooth").addEventListener("change", e => { SETTINGS.setSetting("smoothScroll", e.target.checked); document.body.classList.toggle("smooth", e.target.checked); });
  $("#setTrackClick")?.addEventListener("change", e => SETTINGS.setSetting("trackClick", e.target.value === "double" ? "double" : "single"));
  $("#setPreload").addEventListener("change", e => { SETTINGS.setSetting("preloadNext", e.target.checked); if (curIndex >= 0) schedulePreload(); });
  $("#setContinueLib")?.addEventListener("change", e => {
    SETTINGS.setSetting("continueWithLibrary", e.target.checked);
    if (!e.target.checked && dropQueuedContinuation()) _preloadFor = null;
    if (curIndex >= 0) schedulePreload();
    renderNpPanel();
  });
  const ytStatus = (msg, ok) => { const el = $("#setYtStatus"); if (!el) return; el.textContent = msg; el.style.color = ok ? "#34d399" : (ok === false ? "#f59e0b" : ""); };
  const ytTest = async () => {
    ytStatus("Testing…");
    try { ytStatus(`${await ytConfigPush()}`, true); }
    catch (e) { ytStatus(`${e}`, false); }
  };
  // yt-dlp controls only exist on desktop (hidden on Android) — guard every one.
  $("#setYtPath")?.addEventListener("change", e => { SETTINGS.setSetting("ytdlpPath", e.target.value.trim()); ytTest(); });
  $("#setYtArgs")?.addEventListener("change", e => { SETTINGS.setSetting("ytdlpArgs", e.target.value.trim()); ytTest(); });
  $("#setYtTest")?.addEventListener("click", ytTest);
  $("#setYtInstall")?.addEventListener("click", async () => {
    const btn = $("#setYtInstall"); btn.disabled = true;
    ytStatus("Downloading yt-dlp… (this can take a moment)");
    try { const r = await ytInstall(); $("#setYtPath").value = ""; ytStatus(`Installed: ${r}`, true); flash("yt-dlp installed"); }
    catch (e) { ytStatus(`${e}`, false); }
    finally { btn.disabled = false; }
  });
  $("#setYtPick")?.addEventListener("click", async () => {
    try {
      const p = await T.core.invoke("plugin:dialog|open", { options: { directory: false, multiple: false, title: "Pick the yt-dlp binary" } });
      if (p) { SETTINGS.setSetting("ytdlpPath", p); $("#setYtPath").value = p; ytTest(); }
    } catch (e) { console.error("[yt pick]", e); }
  });
  $("#setCookies")?.addEventListener("change", async e => {
    const prev = S().cookiesBrowser;
    const v = e.target.value;
    if (!v) { SETTINGS.setSetting("cookiesBrowser", ""); ytConfigPush().catch(() => {}); return; }
    const chosen = await askCookieConsent(v);
    if (chosen) { SETTINGS.setSetting("cookiesBrowser", chosen); ytConfigPush().catch(() => {}); flash(`Cookies: ${chosen}`); }
    else { e.target.value = prev.split(":")[0] || ""; }
  });
  $("#setDlQuality")?.addEventListener("change", e => SETTINGS.setSetting("downloadQuality", e.target.value));
  $("#setDlConcurrency")?.addEventListener("change", e => SETTINGS.setSetting("dlConcurrency", Math.max(1, Math.min(4, Number(e.target.value) || 3))));
  for (const [id, key] of [["setAutoLyrics", "autoLyrics"], ["setLyricsSave", "lyricsSaveLocal"], ["setLyricsYoutube", "lyricsYoutubeCaptions"], ["setLyricsLrclib", "lyricsLrclib"], ["setAutoAlternatives", "autoAlternativeSources"]]) {
    $("#" + id)?.addEventListener("change", e => SETTINGS.setSetting(key, e.target.checked));
  }
  $("#setLyricsMode")?.addEventListener("change", e => SETTINGS.setSetting("lyricsLanguageMode", e.target.value));
  $("#setLyricsLanguage")?.addEventListener("change", e => SETTINGS.setSetting("lyricsLanguage", e.target.value));
  $("#setStorageCap")?.addEventListener("change", e => SETTINGS.setSetting("storageCapMb", Math.max(0, Number(e.target.value) || 0)));
  $("#setAutoSave").addEventListener("change", e => SETTINGS.setSetting("autoSaveImports", e.target.checked));
  $("#setDepCheck")?.addEventListener("change", e => SETTINGS.setSetting("dependencyCheckOnLaunch", e.target.checked));
  $("#setDepAuto")?.addEventListener("change", e => SETTINGS.setSetting("autoInstallDependencies", e.target.checked));
  $("#dependencyRefresh")?.addEventListener("click", () => loadDependencyStatus());
  $("#dependencyInstallAll")?.addEventListener("click", () => installDependency("all").catch(() => {}));
  $("#setRpcDelay")?.addEventListener("change", e => SETTINGS.setSetting("rpcDelay", Math.max(0, Math.min(60, Math.round(Number(e.target.value) || 0)))));
  $("#setRpcPause")?.addEventListener("change", e => SETTINGS.setSetting("rpcPauseClear", Math.max(0, Math.min(3600, Math.round(Number(e.target.value) || 0)))));
  $("#setCompactTop").addEventListener("change", e => { SETTINGS.setSetting("compactTopbar", e.target.checked); document.body.classList.toggle("compact-top", e.target.checked); });
  for (const [id, key] of [["setAccA", "customAccentA"], ["setAccB", "customAccentB"]]) {
    // Two pickers make one "custom" accent, applied live; swatch ring drops.
    $("#" + id).addEventListener("input", e => {
      SETTINGS.setSetting(key, e.target.value);
      SETTINGS.setSetting("accent", "custom");
      applyAccent();
      body.querySelectorAll(".swatch").forEach(x => x.classList.remove("on"));
    });
  }
  $("#setIconOnly")?.addEventListener("change", e => { SETTINGS.setSetting("iconOnly", e.target.value); applyIconOnly(); });
  // Checked = names visible, so the stored flag is the inverse of the box.
  $("#setPlNames")?.addEventListener("change", e => { SETTINGS.setSetting("hidePlNames", !e.target.checked); document.body.classList.toggle("pl-no-names", !e.target.checked); });
  $("#setColAlbum")?.addEventListener("change", e => { SETTINGS.setSetting("colAlbum", e.target.checked); applyListCols(); refreshView(); });
  $("#setColDur")?.addEventListener("change", e => { SETTINGS.setSetting("colDur", e.target.checked); applyListCols(); refreshView(); });
  $("#setDefSort")?.addEventListener("change", e => { sortMode = e.target.value; SETTINGS.setSetting("sortMode", sortMode); const sel = $("#sortSel"); if (sel) sel.value = sortMode; refreshView(); });
  $("#setTopPad").addEventListener("input", e => { SETTINGS.setSetting("topbarPad", Number(e.target.value)); document.documentElement.style.setProperty("--topbar-pad", `${e.target.value}px`); });
  $("#setThumbSize").addEventListener("input", e => { SETTINGS.setSetting("thumbSize", Number(e.target.value)); document.documentElement.style.setProperty("--thumb-size", `${e.target.value}px`); });
  $("#setPbPad")?.addEventListener("input", e => { SETTINGS.setSetting("pbPad", Number(e.target.value)); document.documentElement.style.setProperty("--pb-size", `${e.target.value}px`); });
  $("#setThumbImg").addEventListener("change", e => { SETTINGS.setSetting("sliderImage", e.target.value.trim()); applyThumbImage(S()); });
  $("#setThumbPick").addEventListener("click", async () => {
    try {
      const p = await T.core.invoke("plugin:dialog|open", { options: { directory: false, multiple: false, title: "Choose a slider image", filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }] } });
      if (p) { SETTINGS.setSetting("sliderImage", p); $("#setThumbImg").value = p; applyThumbImage(S()); }
    } catch (e) { console.error("[thumb pick]", e); }
  });
  $("#setThumbClear").addEventListener("click", () => { SETTINGS.setSetting("sliderImage", ""); $("#setThumbImg").value = ""; applyThumbImage(S()); });
  $("#setDlDir").addEventListener("change", async e => {
    const path = e.target.value.trim();
    SETTINGS.setSetting("downloadDir", path);
    if (path) await invoke("register_roots", { paths: [path] }).catch(() => {});
  });
  $("#setSpotifyId")?.addEventListener("change", e => SETTINGS.setSetting("spotifyClientId", e.target.value.trim()));
  $("#setSpotifySecret")?.addEventListener("change", e => SETTINGS.setSetting("spotifyClientSecret", e.target.value.trim()));
  body.querySelectorAll("[data-reveal]").forEach(button => button.addEventListener("click", () => {
    const input = $("#" + button.dataset.reveal);
    if (!input) return;
    const reveal = input.type === "password";
    input.type = reveal ? "text" : "password";
    button.textContent = reveal ? "Hide" : "Show";
    button.setAttribute("aria-pressed", String(reveal));
  }));
  $("#setDlPick").addEventListener("click", async () => {
    const path = await pickMusicDirectory("Choose the root MP3 folder", S().downloadDir || "");
    if (path) { SETTINGS.setSetting("downloadDir", path); $("#setDlDir").value = path; }
  });
  $("#setSharedDir").addEventListener("change", async e => {
    const path = e.target.value.trim();
    SETTINGS.setSetting("sharedTracksDir", path);
    if (path) await invoke("register_roots", { paths: [path] }).catch(() => {});
  });
  $("#setSharedPick").addEventListener("click", async () => {
    const path = await pickMusicDirectory("Choose the shared-tracks folder", S().sharedTracksDir || S().downloadDir || "");
    if (path) { SETTINGS.setSetting("sharedTracksDir", path); $("#setSharedDir").value = path; openSettings(); }
  });
  $("#setSharedMove").addEventListener("click", () => { void moveLocalFiles(sharedLocalFiles(), "", S().sharedTracksDir || ""); });
  $("#setRpc")?.addEventListener("change", e => { SETTINGS.setSetting("rpcEnabled", e.target.checked); if (e.target.checked) updateRPC(trackByPath(queue[curIndex]), playing); else clearRPC(); });
  $("#setRpcId")?.addEventListener("change", e => {
    const id = e.target.value.trim();
    if (id && !RPC_APP_ID.test(id)) { setRpcStatus("The Application ID is the 17–20 digit number from the Developer Portal.", true); return; }
    SETTINGS.setSetting("rpcClientId", id);
    if (!id) { clearRPC(); setRpcStatus("Enter your Application ID, then press Test."); return; }
    if (S().rpcEnabled) updateRPC(trackByPath(queue[curIndex]), playing);
    setRpcStatus("Saved — press Test to check the connection with Discord.");
  });
  $("#setRpcTest")?.addEventListener("click", testRPC);
  $("#setRpcTarget")?.addEventListener("change", e => {
    SETTINGS.setSetting("rpcTarget", e.target.value);
    // The previous client keeps a stale presence otherwise.
    clearRPC().then(() => { if (S().rpcEnabled) updateRPC(trackByPath(queue[curIndex]), playing); });
  });
  renderFollowList();
  $("#setUpdMode").addEventListener("change", e => SETTINGS.setSetting("updateMode", e.target.value));
  $("#setUpdCheck").addEventListener("click", () => checkUpdate(true));
  $("#diagLevel").addEventListener("change", renderDiagnosticsPanel);
  $("#diagComponent").addEventListener("input", renderDiagnosticsPanel);
  $("#diagRefresh").addEventListener("click", loadDiagnosticsPanel);
  $("#diagExport").addEventListener("click", async () => {
    try { flash(`Diagnostics exported: ${await diagnostics.exportLog()}`); }
    catch (error) { console.error("[diagnostics] export", error); flash("Diagnostics export failed"); }
  });
  $("#diagClear").addEventListener("click", async () => {
    if (!await askConfirm("Clear diagnostics?", "This removes the local diagnostic history. Export it first if you need it.", "Clear")) return;
    try { await diagnostics.clear(); _diagEntries = []; renderDiagnosticsPanel(); flash("Diagnostics cleared"); }
    catch (error) { console.error("[diagnostics] clear", error); flash("Couldn't clear diagnostics"); }
  });
  $("#updateBtn").addEventListener("click", () => {
    if (!updateBusy && availableVersion) runUpdate();
  });
  renderUpdateBtn();  // reflect state already known from the startup check
  checkUpdate();      // refresh in the background while the panel is open
  currentVersion().then(v => { const el = $("#setCurVer"); if (!el) return; const ota = window.__MP_OTA__; el.textContent = (ota ? `v${ota} (OTA)` : (v ? `v${v}` : "?")) + ` · ${platformName()}`; });
  if (IS_NATIVE) invoke("audio_info").then(cfg => { const el = $("#setAudioInfo"); if (el) el.textContent = cfg ? `Audio output: ${cfg}` : "Audio output: NO DEVICE OPENED — that's why there's no sound"; }).catch(() => {});
  // WebView engine version — pinpoints which CSS/JS features the device lacks.
  { const el = $("#setEngineInfo"); if (el) el.textContent = `Engine: ${navigator.userAgent}` + (window.__MP_OTA__ ? ` · OTA v${window.__MP_OTA__}` : ""); }
  $("#setReset").addEventListener("click", () => { SETTINGS.resetSettings(); applySettings(); refreshView(); openSettings(); flash("Settings reset to defaults"); });
  // Live storage usage of the download folder (best-effort, async).
  if (IS_NATIVE) {
    const dlDir = S().downloadDir || (IS_ANDROID ? ANDROID_MUSIC_DIR + "/MusicPlayer" : "");
    if (dlDir) invoke("folder_size", { path: dlDir }).then(bytes => {
      const el = $("#setStorageUse"); if (!el) return;
      const mb = bytes / (1024 * 1024);
      const cap = Number(S().storageCapMb) || 0;
      el.innerHTML = `Currently <b>${mb < 1024 ? mb.toFixed(0) + " MB" : (mb / 1024).toFixed(2) + " GB"}</b> used${cap ? ` of ${cap} MB` : ""}. When the folder reaches the cap, new downloads are skipped.`;
    }).catch(() => {});
  }
  $("#settingsModal").hidden = false;
}

// ─── Followed playlists: periodically re-fetch an external playlist and
// auto-add its NEW tracks to a local playlist (and optionally auto-download
// them to the library). Persisted in store "follows". ───
let follows = []; // {id, url, title, playlistId, autoDownload, enabled, knownIds[], lastChecked}
let _followsBusy = false;
const FOLLOW_IVALS = { launch: 0, "1h": 3600e3, "6h": 6 * 3600e3, "24h": 24 * 3600e3 };
function followIntervalMs() {
  if (S().followInterval === "custom") return Math.max(5, Math.min(10080, Number(S().followIntervalMinutes) || 360)) * 60e3;
  return FOLLOW_IVALS[S().followInterval] ?? FOLLOW_IVALS["6h"];
}

async function loadFollows() {
  const raw = await storeLoad("follows");
  if (raw) { try { follows = JSON.parse(raw); } catch {} }
  if (!Array.isArray(follows)) follows = [];
}
function saveFollows() { void storeSaveQuietly("follows", JSON.stringify(follows)); }
function followFor(playlistId) { return follows.find(f => f.playlistId === playlistId && f.enabled !== false); }

// The playlist may point at the LOCAL file while the upstream track is "yt:id" —
// once downloaded, replacePath swaps yt: → D:\music\…[id].mp3, so a raw
// paths.has("yt:id") misses it. Match by videoId against every local entry.
function findInPlaylistLocal(pl, id) {
  if (!pl || !id) return null;
  const tag = `[${id}]`;
  for (const p of pl.paths) {
    if (isOnline(p)) { if (ytId(p) === id) return p; continue; }
    if (String(p).includes(tag) || videoIdOf(p) === id) return p;
  }
  return null;
}
function localPathsHas(pl, ytPath) {
  if (!pl) return false;
  if (pl.paths.includes(ytPath)) return true;
  return !!findInPlaylistLocal(pl, ytId(ytPath));
}

// `skipIds` are the tracks the user deliberately left unticked when importing.
// They must be remembered: they ARE in knownIds (so they don't come back as
// "brand new"), which made checkFollow classify them as *missing* — known, but
// absent from the playlist and off disk — and "restore" them, downloading the
// whole set the user had just declined.
function addFollow({ url, title, playlistId, autoDownload, knownIds, skipIds }) {
  const dup = follows.find(f => f.url === url);
  if (dup) { // re-following the same URL updates the existing follow
    Object.assign(dup, { title: title || dup.title, playlistId, autoDownload, enabled: true });
    dup.knownIds = [...new Set([...(dup.knownIds || []), ...knownIds])];
    // A track ticked on a later import is a deliberate opt-in: stop skipping it.
    const picked = new Set(knownIds || []);
    dup.skipIds = [...new Set([...(dup.skipIds || []).filter(id => !picked.has(id) || (skipIds || []).includes(id)), ...(skipIds || [])])];
  } else {
    follows.push({ id: crypto.randomUUID(), url, title: title || "Playlist", playlistId, autoDownload: !!autoDownload, enabled: true, knownIds, skipIds: skipIds || [], lastChecked: Date.now() });
  }
  saveFollows();
}

async function checkFollow(f, manual = false) {
  const pl = PL.getPlaylists().find(p => p.id === f.playlistId);
  if (!pl) {
    if (f.enabled !== false) { f.enabled = false; saveFollows(); renderPlaylists(); }
    if (manual) flash(`“${f.title}”: target playlist no longer exists`);
    return 0;
  }
  let res;
  try { res = await invoke("yt_playlist", { url: f.url }); }
  catch (e) { console.warn("[follow]", f.title, e); if (manual) flash(`“${f.title}”: check failed — ${e}`); return 0; }
  f.lastChecked = Date.now();
  if (res.title) f.title = res.title;
  const tracks = (res.tracks || []).map(onlineFromResult);
  const known = new Set(f.knownIds || []);
  const skip = new Set(f.skipIds || []); // unticked at import — never restore these
  const brandNew = tracks.filter(t => !known.has(ytId(t.path)) && !skip.has(ytId(t.path)));
  // A known track is "missing" only if we really don't have it: its local copy
  // replaces its yt: path in the playlist on download, so a raw path check would
  // flag EVERY downloaded follow as missing → autoDownload re-downloaded the
  // whole playlist on every launch. Test the actual local file / live queue too.
  const inQueue = new Set(dlQueue.filter(d => d.status === "done" || d.status === "queued" || d.status === "active").map(d => ytId(d.path)));
  const hasLocal = id => !!(findInPlaylistLocal(pl, id) || libraryLocalFor(id) || inQueue.has(id));
  const missing = tracks.filter(t => known.has(ytId(t.path)) && !skip.has(ytId(t.path)) && !localPathsHas(pl, t.path) && !hasLocal(ytId(t.path)));
  const fresh = [...brandNew, ...missing];
  f.knownIds = [...new Set([...(f.knownIds || []), ...tracks.map(t => ytId(t.path))])];
  // Never resurrect a track deleted on purpose: it leaves the follow's mirror
  // playlist and its metadata isn't kept. (checkForNewTracks skips them too.)
  const wanted = fresh.filter(t => !suppressedSet.has(ytId(t.path)));
  if (!wanted.length) { if (manual) flash(`“${f.title}” — no new tracks`); return 0; }
  wanted.forEach(t => onlineIndex.set(t.path, t));
  if (pl) wanted.forEach(t => PL.addToPlaylist(f.playlistId, t.path));
  await saveOnline();
  renderPlaylists(); refreshView();
  // Auto-download is decided per follow and stands on its own: the checkbox
  // ("Auto-download new tracks to the library") downloads right away, whatever
  // the global "new tracks" setting is — that setting gates the batched consent
  // prompt for follows that did NOT opt in, not this per-follow choice.
  if (f.autoDownload) downloadTracks(wanted.map(t => t.path), false, pl?.downloadDir || "");
  const fb = brandNew.filter(t => !suppressedSet.has(ytId(t.path))).length;
  const ms = missing.filter(t => !suppressedSet.has(ytId(t.path))).length;
  const label = fb && ms
    ? `${fb} new + ${ms} restored`
    : fb ? `${fb} new track${fb === 1 ? "" : "s"}`
    : `${ms} restored track${ms === 1 ? "" : "s"}`;
  flash(`${label} from “${f.title}”${pl ? ` → “${pl.name}”` : ""}${f.autoDownload ? " · downloading" : ""}`);
  return wanted.length;
}

async function checkFollows(manual = false, respectDue = false) {
  if (!IS_NATIVE || _followsBusy) return;
  _followsBusy = true;
  // Visible in the Activity drawer like searches and imports: a check that
  // queries YouTube for several minutes must not be invisible, or the app looks
  // frozen and gets relaunched on top of itself.
  const tid = taskStart("Checking follows", { detail: "starting…", pct: 0 });
  try {
    const ivMs = followIntervalMs();
    const due = [...follows].filter(f => f.enabled !== false
      && !(respectDue && (ivMs === 0 || Date.now() - (f.lastChecked || 0) < ivMs)));
    let total = 0, ran = 0;
    for (const f of due) {
      taskUpdate(tid, { detail: `${f.title || "playlist"} (${ran + 1}/${due.length})`, pct: Math.round((ran / due.length) * 100) });
      total += await checkFollow(f, manual);
      ran++;
      await sleep(1500); // pacing between yt-dlp calls
    }
    saveFollows();
    taskEnd(tid, {
      detail: !ran ? "nothing to check" : total ? `${total} new track${total === 1 ? "" : "s"}` : "up to date",
      // Clickable only when there is something new to go and see.
      onClick: total ? () => { renderPlaylists(); refreshView(); } : null,
    });
    if (manual) flash(!ran ? "No followed playlists to check" : total ? `${total} new track${total === 1 ? "" : "s"} added` : "Follows are up to date");
  } catch (e) {
    taskEnd(tid, { status: "error", detail: String(e).slice(0, 80) });
    if (manual) flash(`Follow check failed: ${e}`);
  } finally { _followsBusy = false; }
}

// ─── New-tracks check with consent ───
// Followed-playlist refreshes (above) adopt new titles into local playlists but
// must never silently download them. On launch and from the refresh entry point
// this re-reads the followed playlists once, collects the tracks that are
// genuinely new (not in the library, not known-unavailable, not deleted on
// purpose, not previously refused) and applies the "new tracks" setting:
//   ask  → one confirm for the batch; "Not now" remembers just these ids forever.
//   auto → enqueue the normal download pipeline straight away, no prompt.
//   off  → never propose anything (manual "Check all now" still works).
let _newTracksBusy = false;
async function checkForNewTracks(manual = false) {
  if (!IS_NATIVE || _newTracksBusy) return;
  if (!manual && S().newTrackBehavior === "off") return;
  if (!follows.some(f => f.enabled !== false)) { if (manual) flash("No followed playlists to check"); return; }
  _newTracksBusy = true;
  try {
    await checkFollows(manual); // refresh the mirrors (adds titles; downloads only when per-follow + "auto" say so)
    if (!manual && S().newTrackBehavior === "off") return; // switched mid-check: still download nothing
    const libIds = new Set(library.map(t => videoIdOf(t.path)).filter(Boolean));
    const plIds = new Set();
    for (const pl of PL.getPlaylists()) for (const p of pl.paths) { const v = videoIdOf(p); if (v) plIds.add(v); }
    const cand = [];
    for (const [p, t] of onlineIndex) {
      if (!isOnline(p)) continue;
      const id = ytId(p);
      if (libIds.has(id) || plIds.has(id) || dlBlock[id] || dlDeclined.has(id) || suppressedSet.has(id)) continue;
      if (libraryLocalFor(id)) continue; // already downloaded somewhere
      // Not visible in any followed playlist: proposing it would be a surprise.
      // This guard used to be skipped for manual checks ("the user is asking, so
      // everything unknown is fair game") — but onlineIndex is not a list of
      // things the user wants. It accumulates EVERY YouTube search result, every
      // previewed import, and the whole index pulled from another device. So
      // "Check now" offered to download hundreds of titles the user had merely
      // glanced at, under a dialog that claims "From your followed playlists".
      // Manual means "check my follows now", not "download my browsing history".
      const linked = follows.some(f => f.enabled !== false && (f.knownIds || []).includes(id));
      if (!linked) continue;
      if (follows.some(f => (f.skipIds || []).includes(id))) continue; // deliberately unticked at import
      cand.push(t);
    }
    if (!cand.length) { if (manual) flash("No new tracks at the source"); return; }
    const mode = manual ? "ask" : S().newTrackBehavior;
    if (mode === "auto") {
      flash(`Downloading ${cand.length} new track${cand.length === 1 ? "" : "s"}`);
      for (const t of cand) dlDeclined.delete(ytId(t.path));
      saveDeclined();
      downloadTracks(cand.map(t => t.path));
      return;
    }
    if (mode !== "ask") return;
    const titles = cand.slice(0, 5).map(t => `• ${t.title || t.path}`).join("\n");
    const more = cand.length > 5 ? `\n… and ${cand.length - 5} more` : "";
    const okDl = await askConfirm(
      `Download ${cand.length} new track${cand.length === 1 ? "" : "s"}?`,
      `${titles}${more}\n\nFrom your followed playlists. Choosing “Not now” never proposes these again.`,
      "Download", "Not now");
    if (okDl === true) {
      for (const t of cand) dlDeclined.delete(ytId(t.path));
      saveDeclined();
      downloadTracks(cand.map(t => t.path));
    } else if (okDl === false) {
      for (const t of cand) dlDeclined.add(ytId(t.path));
      saveDeclined();
      flash(`${cand.length} track${cand.length === 1 ? "" : "s"} won't be proposed again`);
    }
    // Dialog dismissed (Esc / backdrop): leave everything undecided for next time.
  } catch (e) {
    console.warn("[new tracks]", e);
    if (manual) flash(`Check failed: ${e}`);
  } finally { _newTracksBusy = false; }
}

// ─── Self-update (instant frontend update, or the release installer) ───
let updateBusy = false, availableVersion = "";
let _updChecking = false, _updStage = "", _updStatusText = "", _updStatusError = false, _updPct = -1;
async function currentVersion() {
  try { return await T.app.getVersion(); } catch { return ""; }
}
function setUpdateStatus(text, { stage = _updStage, isError = false } = {}) {
  _updStage = stage;
  _updStatusText = text || "";
  _updStatusError = !!isError;
  renderUpdateBtn();
}
// The Update controls live in Settings → System, so they only exist in the DOM
// while the panel is open. Reflect the current state onto them when present.
function renderUpdateBtn() {
  const checkBtn = $("#setUpdCheck");
  if (checkBtn) {
    checkBtn.disabled = _updChecking || updateBusy;
    checkBtn.innerHTML = _updChecking ? `${ic(IC.refresh)} Checking…` : `${ic(IC.refresh)} Check now`;
    checkBtn.classList.toggle("spinning", _updChecking);
  }
  const statusEl = $("#setUpdStatus");
  if (statusEl) {
    statusEl.hidden = !_updStatusText;
    statusEl.textContent = _updStatusText;
    statusEl.classList.toggle("set-error", _updStatusError);
    statusEl.classList.toggle("upd-active", !_updStatusError && (_updChecking || updateBusy));
  }
  const btn = $("#updateBtn");
  if (!btn) return;
  btn.disabled = updateBusy;
  const isDownload = _releaseInfo && (_releaseInfo.asset_url || _releaseInfo.page_url);
  if (updateBusy) {
    btn.hidden = false;
    const ver = availableVersion ? ` v${availableVersion}` : "";
    if (_updStage === "waiting") btn.textContent = `Queued${ver}…`;
    else if (_updStage === "launching") btn.textContent = `Installing${ver}…`;
    else if (_updStage === "reloading") btn.textContent = `Reloading${ver}…`;
    else if (_otaMode) btn.textContent = `Updating${ver}…`;
    else btn.textContent = _updPct >= 0 ? `Downloading ${_updPct}%…` : `Downloading${ver}…`;
  } else if (availableVersion) {
    btn.hidden = false;
    btn.textContent = _otaMode ? `Update to v${availableVersion} (instant)` : (isDownload ? `Download v${availableVersion}` : `Update to v${availableVersion}`);
  } else {
    btn.hidden = true;
  }
}
// cmp semver-ish "a.b.c" → -1 / 0 / 1
function verCmp(a, b) {
  const pa = String(a).split("."), pb = String(b).split(".");
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (Number(pa[i]) || 0) - (Number(pb[i]) || 0);
    if (d) return d < 0 ? -1 : 1;
  }
  return 0;
}
let _releaseInfo = null; // { version, asset_url, page_url, platform }
let _otaMode = false;    // an instant (no-reinstall) frontend update is available
let _updChecked = false; // first check of the session = the boot check
async function checkUpdate(manual = false) {
  if (!IS_NATIVE || _updChecking || updateBusy) return;
  if (!manual && S().updateMode === "off") return;
  _updChecking = true;
  if (manual) {
    setUpdateStatus("Checking for updates…", { stage: "checking" });
    flash("Checking for updates…");
  } else {
    renderUpdateBtn();
  }
  // Auto mode applies the OTA only on the BOOT check — it reloads the app, so
  // a later background check must not yank a playing session; those show the
  // Update button instead. Release installs (below) are safe to auto-run any
  // time: the download runs in the background and Android's install prompt /
  // the desktop installer only appears once it's ready.
  const atBoot = !_updChecked; _updChecked = true;
  const autoMode = S().updateMode === "auto" && !manual;
  // Native (non-OTA) updates are hands-off in every mode except "off": the
  // installer downloads in the background, then waits until nothing plays
  // (runUpdate → waitUntilIdle) before it restarts the app. checkUpdate also
  // runs when Settings opens and every few hours, so installing straight away
  // used to close the app in the middle of a song. "Notify me" only governs the
  // OTA path below, which reloads the running app and does have to ask.
  const autoNative = S().updateMode !== "off" && !manual;
  // Prefer an over-the-air frontend update: it applies instantly, no reinstall,
  // on every platform. Only fall back to the APK/installer path (native code
  // changes) when no OTA is offered.
  try {
    try {
      const ota = await invoke("ota_check");
      if (ota && ota.available) {
        _otaMode = true; availableVersion = ota.version; _releaseInfo = null;
        _updChecking = false;
        if (autoMode) {
          setUpdateStatus(`Instant update v${ota.version} found — starting…`, { stage: "applying" });
          runUpdate({ auto: true, waitIdle: !atBoot });
          return;
        }
        setUpdateStatus(`Instant update available: v${ota.current} → v${ota.version}`, { stage: "" });
        if (manual) flash(`Instant update available: v${ota.current} → v${ota.version}`);
        return;
      }
      _otaMode = false;
    } catch (e) { _otaMode = false; }
    const cur = await currentVersion();
    try {
      const rel = await invoke("latest_release");
      _releaseInfo = rel;
      if (rel.version && cur && verCmp(rel.version, cur) > 0) {
        availableVersion = rel.version;
        _updChecking = false;
        // Hands-off in every mode but "off": the setup downloads, then launches
        // once nothing plays.
        if (autoNative) {
          setUpdateStatus(`Update v${rel.version} found — starting download…`, { stage: "downloading" });
          runUpdate({ auto: true, waitIdle: !atBoot });
          return;
        }
        setUpdateStatus(`Update available: v${cur} → v${rel.version}`, { stage: "" });
        if (manual) flash(`Update available: v${cur} → v${rel.version}`);
      } else {
        availableVersion = "";
        if (manual) {
          setUpdateStatus(`Up to date (v${cur})`, { stage: "" });
          flash(`Up to date (v${cur})`);
        }
      }
    } catch (e) {
      availableVersion = "";
      if (manual) {
        setUpdateStatus(`Could not check updates: ${e}`, { stage: "error", isError: true });
        flash(`Could not check updates: ${e}`);
      }
    }
  } finally {
    _updChecking = false;
    renderUpdateBtn();
  }
}
// Background updates reload or restart the app: wait until nothing plays, then
// count down visibly — starting playback again postpones the install.
const UPDATE_IDLE_COUNTDOWN = 15;
async function waitUntilIdle(label) {
  for (;;) {
    if (playing) {
      setUpdateStatus(`${label} ready — waiting for playback to stop before installing…`, { stage: "waiting" });
      flash(`${label} ready — will install once playback stops`);
    }
    while (playing) await sleep(5000);
    const tid = taskStart(label, { detail: `installing in ${UPDATE_IDLE_COUNTDOWN} s — play something to postpone` });
    setUpdateStatus(`${label} installs in ${UPDATE_IDLE_COUNTDOWN} s — play something to postpone`, { stage: "waiting" });
    flash(`${label} installs in ${UPDATE_IDLE_COUNTDOWN} s — play something to postpone`);
    let left = UPDATE_IDLE_COUNTDOWN;
    while (left > 0 && !playing) {
      await sleep(1000); left--;
      taskUpdate(tid, { detail: `installing in ${left} s — play something to postpone` });
      setUpdateStatus(`${label} installs in ${left} s — play something to postpone`, { stage: "waiting" });
    }
    if (!playing) { taskEnd(tid, { detail: "installing…", ttl: 4000 }); return; }
    taskEnd(tid, { detail: "postponed until playback stops", ttl: 4000 });
    setUpdateStatus(`${label} postponed until playback stops`, { stage: "waiting" });
  }
}
async function runUpdate({ auto = false, waitIdle = false } = {}) {
  if (updateBusy || !IS_NATIVE) return;
  const ver = availableVersion || _releaseInfo?.version || "";
  const label = ver ? `Update v${ver}` : "Update";
  // Instant OTA path: download the new frontend and reload into it — no
  // reinstall, works everywhere. The index.html bootstrap picks it up on reload.
  if (_otaMode) {
    updateBusy = true; _updPct = -1;
    diagnostics.record("info", "updater", "ota_started", `${label} started (auto=${auto})`);
    setUpdateStatus(`${label} started — downloading instant update…`, { stage: "applying" });
    flash(`${label} started — applying instant update…`);
    let tid = null;
    try {
      if (auto && waitIdle) await waitUntilIdle(label);
      tid = taskStart(label, { detail: "applying instant update…" });
      setUpdateStatus(`${label} in progress — installing files…`, { stage: "applying" });
      const v = await invoke("ota_apply");
      taskEnd(tid, { detail: `updated to v${v} — reloading…`, ttl: 4000 });
      setUpdateStatus(`Updated to v${v} — reloading Music Player…`, { stage: "reloading" });
      flash(`Updated to v${v} — reloading…`);
      setTimeout(() => location.reload(), 700);
    } catch (e) {
      if (tid) taskEnd(tid, { status: "error", detail: String(e) });
      updateBusy = false;
      setUpdateStatus(`Update failed: ${e}`, { stage: "error", isError: true });
      flash(`Update failed: ${e}`);
    }
    return;
  }
  // GitHub release download. Fetch the release info on the fly if the earlier
  // check didn't populate it (e.g. it errored the first time).
  if (!_releaseInfo) {
    try { _releaseInfo = await invoke("latest_release"); }
    catch (e) { setUpdateStatus(`Could not find a release: ${e}`, { stage: "error", isError: true }); flash(`Could not find a release: ${e}`); return; }
  }
  const url = _releaseInfo && (_releaseInfo.asset_url || _releaseInfo.page_url);
  if (!url) { setUpdateStatus("No downloadable release found for this platform.", { stage: "error", isError: true }); flash("No downloadable release found for this platform"); return; }
  // Android: download the APK in-app (with progress in the Activity center),
  // then hand it straight to the system installer — no browser, no GitHub,
  // just "Install". Falls back to opening the download if anything fails.
  if (IS_ANDROID && _releaseInfo.asset_url) {
    updateBusy = true; _updPct = 0;
    const tid = taskStart(label, { detail: "downloading APK… 0%" });
    _apkTask = tid;
    setUpdateStatus(`${label} started — downloading APK (0%)…`, { stage: "downloading" });
    flash(`${label} started — downloading APK…`);
    try {
      const path = await invoke("download_apk", { url: _releaseInfo.asset_url });
      taskEnd(tid, { detail: "downloaded — installer opened", ttl: 8000 });
      setUpdateStatus(`Launching installer for v${ver || "latest"}…`, { stage: "launching" });
      await invoke("install_apk", { path });
      flash("Tap Install in the Android prompt — your settings are kept");
    } catch (e) {
      taskEnd(tid, { status: "error", detail: String(e) });
      setUpdateStatus(`Download failed: ${e}`, { stage: "error", isError: true });
      try { await invoke("open_url", { url }); flash("Opening the APK download instead…"); } catch {}
    }
    _apkTask = null; updateBusy = false; _updPct = -1; renderUpdateBtn();
    return;
  }
  // Desktop installer builds (Windows): download the setup in-app — progress in
  // Settings → System AND the Activity center — then verify SHA-256 and launch.
  // GitHub only opens as the last-resort fallback (e.g. an old binary that
  // doesn't know the download_installer command yet).
  if (!IS_ANDROID && _releaseInfo?.asset_url) {
    updateBusy = true; _updPct = 0;
    const tid = taskStart(label, { detail: "downloading installer… 0%" });
    _apkTask = tid;
    diagnostics.record("info", "updater", "installer_started", `${label} download started (auto=${auto})`);
    setUpdateStatus(`${label} started — downloading installer (0%)…`, { stage: "downloading" });
    flash(`${label} started — downloading installer…`);
    try {
      const path = await invoke("download_installer", { url: _releaseInfo.asset_url });
      taskEnd(tid, { detail: auto && waitIdle ? "downloaded — installs once playback stops" : "downloaded — launching installer…", ttl: 8000 });
      if (auto && waitIdle) await waitUntilIdle(label);
      diagnostics.record("info", "updater", "installer_launched", `${label} installer launched`);
      setUpdateStatus(`Launching installer for v${ver || "latest"} — Music Player will restart automatically…`, { stage: "launching" });
      flash(`Launching ${label} installer — Music Player will restart automatically. Your settings are kept.`);
      await invoke("run_installer", { path });
      _apkTask = null;
      return;
    } catch (e) {
      taskEnd(tid, { status: "error", detail: String(e) });
      _apkTask = null; updateBusy = false; _updPct = -1;
      setUpdateStatus(`Update failed: ${e}`, { stage: "error", isError: true });
      flash(`Update failed: ${e}`);
      try { await invoke("open_url", { url }); flash("Opening the download instead…"); } catch {}
    }
    return;
  }
  try {
    setUpdateStatus(`Opening download page for ${label}…`, { stage: "launching" });
    await invoke("open_url", { url });
    flash(IS_ANDROID ? "Opening the APK download — open the file to install" : `Opening download page for ${label}…`);
  } catch (e) { setUpdateStatus(`Could not open download: ${e}`, { stage: "error", isError: true }); flash(`Could not open the download: ${e}`); }
}

// ─── Cookies consent: explicit accept with a countdown + detected accounts ───
let _ckResolve = null, _ckTimer = null;
function closeCookieConsent(val) {
  clearInterval(_ckTimer); _ckTimer = null;
  $("#cookieModal").hidden = true;
  const r = _ckResolve; _ckResolve = null;
  r?.(val);
}
// Returns the chosen "browser" / "browser:Profile" or null if declined.
async function askCookieConsent(browser) {
  const host = $("#ckList");
  host.innerHTML = `<div class="nx-note">Looking for installed browsers…</div>`;
  $("#cookieModal").hidden = false;
  const ok = $("#ckOk");
  // The countdown writes into a dedicated label span, never the button itself:
  // setting textContent on the button would wipe the icon next to it.
  const okLbl = $("#ckOkLbl") || ok;
  ok.disabled = true;
  ok.classList.remove("timer-armed");
  void ok.offsetWidth;
  ok.classList.add("timer-armed");
  let left = 5;
  okLbl.textContent = `Accept (${left})`;
  clearInterval(_ckTimer);
  _ckTimer = setInterval(() => {
    left--;
    if (left <= 0) { clearInterval(_ckTimer); ok.disabled = false; ok.classList.remove("timer-armed"); okLbl.textContent = "Accept"; }
    else okLbl.textContent = `Accept (${left})`;
  }, 1000);
  let infos = [];
  try { infos = await invoke("detect_browsers") || []; } catch {}
  const options = [];
  for (const b of infos) {
    if (browser && b.browser !== browser) continue;
    for (const prof of b.profiles) {
      options.push({ value: b.profiles.length > 1 || prof !== "Default" ? `${b.browser}:${prof}` : b.browser, label: `${b.browser} — ${prof} (${b.source})` });
    }
  }
  if (!options.length) options.push({ value: browser || "firefox", label: `${browser || "firefox"} — no profile found on disk (may fail)` });
  host.innerHTML = `<div class="ck-title">Detected accounts/profiles — pick which one yt-dlp will use:</div>` +
    options.map((o, i) => `<label class="ck-opt"><input type="radio" name="ckopt" value="${esc(o.value)}" ${i === 0 ? "checked" : ""}> ${esc(o.label)}</label>`).join("");
  return new Promise(res => { _ckResolve = res; });
}
function wireCookieConsent() {
  $("#ckOk").addEventListener("click", () => closeCookieConsent(document.querySelector("input[name=ckopt]:checked")?.value || null));
  $("#ckCancel").addEventListener("click", () => closeCookieConsent(null));
  $("#cookieModal").addEventListener("click", e => { if (e.target.id === "cookieModal") closeCookieConsent(null); });
}

// ─── yt-dlp configuration + first-run setup wizard ───
// Pushes the saved yt-dlp path + cookies browser to the backend; empty path =
// auto-detect (PATH, ~/Desktop/*/bin, removable drives, linuxbrew).
async function ytConfigPush() {
  if (!IS_NATIVE) return "";
  try { return await invoke("yt_config", { path: S().ytdlpPath || "", cookies: S().cookiesBrowser || "", args: S().ytdlpArgs || "", autoInstall: S().autoInstallDependencies !== false }); }
  catch (e) { console.warn("[yt config]", e); throw e; }
}
// Download the standalone yt-dlp (self-contained) into ~/.local/bin. Clears any
// stale explicit path so auto-detect picks up the fresh copy afterwards.
async function ytInstall() {
  if (!IS_NATIVE) throw new Error("native app only");
  const r = await invoke("yt_install");
  SETTINGS.setSetting("ytdlpPath", "");
  return r;
}
function renderDependencyReport(hostId, report) {
  const host = $("#" + hostId);
  if (!host) return;
  host.innerHTML = (report?.items || []).map(dep => {
    const cls = dep.installed ? "ready" : dep.blocked ? "blocked" : "missing";
    const sub = dep.installed
      ? (dep.version || "Ready")
      : dep.blocked
        ? (dep.detail || "Blocked by Windows Smart App Control — built-in engine active")
        : "Optional · built-in Rust engine active";
    return `
    <article class="dependency-card ${cls}">
      <span class="dependency-state" aria-hidden="true">${dep.installed ? IC.check : IC.alert}</span>
      <span class="dependency-copy"><b>${esc(dep.label)}</b><small title="${esc(sub)}">${esc(sub)}</small><code title="${esc(dep.path || "")}">${esc(dep.path || "Optional — install to the managed app folder")}</code></span>
      <button class="btn-line sm" data-dependency-install="${esc(dep.id)}" ${dep.can_install && !dep.blocked ? "" : "disabled"}>${dep.blocked ? "Blocked" : dep.installed ? "Repair" : "Install"}</button>
    </article>`;
  }).join("");
  host.querySelectorAll("[data-dependency-install]").forEach(button => button.addEventListener("click", () => installDependency(button.dataset.dependencyInstall, hostId)));
  const path = report?.managed_dir || report?.managedDir;
  const managed = host.parentElement?.querySelector("[data-dependency-managed]");
  if (managed && path) managed.textContent = `Managed folder: ${path}`;
}
async function loadDependencyStatus(hostId = "dependencyList", statusId = "dependencyStatus") {
  const status = $("#" + statusId);
  if (!IS_NATIVE) { if (status) status.textContent = "Dependency management needs the desktop app."; return null; }
  if (status) status.textContent = "Checking dependencies…";
  try {
    const report = await invoke("dependency_status");
    renderDependencyReport(hostId, report);
    const blocked = (report.items || []).filter(item => item.blocked).length;
    const missing = (report.items || []).filter(item => !item.installed && !item.blocked).length;
    if (status) {
      if (blocked) status.textContent = `${blocked} optional tool${blocked === 1 ? "" : "s"} blocked by Windows Application Control (built-in Rust YouTube engine stays active).`;
      else status.textContent = missing ? `${missing} optional dependency${missing === 1 ? "" : "ies"} not installed (built-in Rust engine active).` : "Everything is ready.";
    }
    return report;
  } catch (error) { if (status) status.textContent = `Check failed: ${error}`; return null; }
}
async function installDependency(dependency = "all", hostId = "dependencyList", statusId = hostId === "suDependencyList" ? "suDependencyStatus" : "dependencyStatus") {
  const status = $("#" + statusId);
  const buttons = document.querySelectorAll(`#${hostId} button, [data-dependency-all="${hostId}"]`);
  buttons.forEach(button => { button.disabled = true; });
  if (status) status.textContent = dependency === "all" ? "Downloading and installing dependencies… FFmpeg can take a few minutes." : `Installing ${dependency}…`;
  try {
    const report = await invoke("dependency_install", { dependency });
    renderDependencyReport(hostId, report);
    if (status) status.textContent = "Installation complete — all detected tools are shown above.";
    SETTINGS.setSetting("ytdlpPath", "");
    return report;
  } catch (error) { if (status) status.textContent = `Installation failed: ${error}`; throw error; }
  finally { buttons.forEach(button => { button.disabled = false; }); }
}
async function maintainDependencies() {
  if (!IS_NATIVE || !S().dependencyCheckOnLaunch) return;
  try {
    const report = await invoke("dependency_status");
    if (!S().autoInstallDependencies) return;
    // Never retry binaries blocked by Windows Smart App Control / WDAC (os error 4551):
    // repeating installs re-downloads ~200 MB of unsigned archives and triggers security popups.
    const installable = (report.items || []).filter(item => !item.installed && !item.blocked && item.can_install);
    if (!installable.length) return;
    const hasBlocked = (report.items || []).some(item => item.blocked);
    if (!hasBlocked) await invoke("dependency_install", { dependency: "all" });
    else for (const item of installable) await invoke("dependency_install", { dependency: item.id });
  } catch (error) { console.warn("[dependencies]", error); }
}
function setupStep(n) {
  document.querySelectorAll("#setupModal .setup-step").forEach(el => el.hidden = el.dataset.step !== String(n));
  document.querySelectorAll("#setupModal [data-setup-progress]").forEach(el => el.classList.toggle("on", Number(el.dataset.setupProgress) <= n));
  $("#setupTitle").textContent = n === 0 ? "Welcome" : "Set up Music Player";
}
async function setupDetect() {
  if (IS_ANDROID) { $("#suDependencyStatus").textContent = "The Android build includes its own media engine."; return; }
  await loadDependencyStatus("suDependencyList", "suDependencyStatus");
}
function finishSetup() {
  SETTINGS.setSetting("setupDone", true);
  $("#setupModal").hidden = true;
  flash("Setup saved — enjoy!");
}
function openSetup() {
  $("#suCookies").value = S().cookiesBrowser || "";
  $("#suDlDir").value = S().downloadDir || "";
  $("#suPrefLocal").checked = S().preferLocal;
  $("#suAutoSave").checked = S().autoSaveImports;
  $("#suNotify").checked = S().notifyOnChange;
  $("#suAutoLyrics").checked = !!S().autoLyrics;
  $("#suLyricsSave").checked = !!S().lyricsSaveLocal;
  $("#suLyricsMode").value = S().lyricsLanguageMode || "original";
  $("#suLyricsLanguage").value = S().lyricsLanguage || "fr";
  $("#suAutoAlt").checked = !!S().autoAlternativeSources;
  $("#suAutoFollow").checked = S().autoFollowImports;
  $("#suFollowDl").checked = S().autoDownloadFollows;
  $("#suFollowIv").value = S().followInterval;
  $("#suNewTracks").value = S().newTrackBehavior;
  $("#suResumeDl").checked = S().resumeDownloads;
  $("#suAutoDeps").checked = S().autoInstallDependencies;
  $("#suDepCheck").checked = S().dependencyCheckOnLaunch;
  setupStep(0);
  $("#setupModal").hidden = false;
}
function wireSetup() {
  $("#suDefaults").addEventListener("click", () => { finishSetup(); ytConfigPush().catch(() => {}); maintainDependencies(); });
  $("#suConfigure").addEventListener("click", () => { setupStep(1); setupDetect(); });
  $("#suYtRetry").addEventListener("click", () => { SETTINGS.setSetting("ytdlpPath", ""); setupDetect(); });
  $("#suDepInstallAll").addEventListener("click", () => installDependency("all", "suDependencyList").catch(() => {}));
  $("#suYtPick").addEventListener("click", async () => {
    try {
      const p = await T.core.invoke("plugin:dialog|open", { options: { directory: false, multiple: false, title: "Pick the yt-dlp binary" } });
      if (p) { SETTINGS.setSetting("ytdlpPath", p); setupDetect(); }
    } catch (e) { console.error("[setup pick]", e); }
  });
  document.querySelectorAll("#setupModal .su-next").forEach(b => b.addEventListener("click", async () => {
    const cur = Number(b.closest(".setup-step").dataset.step);
    if (cur === 2) {
      const v = $("#suCookies").value;
      if (v) {
        const chosen = await askCookieConsent(v);
        if (!chosen) { $("#suCookies").value = ""; SETTINGS.setSetting("cookiesBrowser", ""); setupStep(cur + 1); return; }
        SETTINGS.setSetting("cookiesBrowser", chosen);
      } else SETTINGS.setSetting("cookiesBrowser", "");
    }
    setupStep(cur + 1);
  }));
  $("#suDlPick").addEventListener("click", async () => {
    try {
      const p = await T.core.invoke("plugin:dialog|open", { options: { directory: true, multiple: false, title: "Choose the download folder" } });
      if (p) $("#suDlDir").value = p;
    } catch (e) { console.error("[setup dir]", e); }
  });
  $("#suFinish").addEventListener("click", () => {
    SETTINGS.setSetting("cookiesBrowser", $("#suCookies").value);
    SETTINGS.setSetting("downloadDir", $("#suDlDir").value.trim());
    SETTINGS.setSetting("preferLocal", $("#suPrefLocal").checked);
    SETTINGS.setSetting("autoSaveImports", $("#suAutoSave").checked);
    SETTINGS.setSetting("notifyOnChange", $("#suNotify").checked);
    SETTINGS.setSetting("autoLyrics", $("#suAutoLyrics").checked);
    SETTINGS.setSetting("lyricsSaveLocal", $("#suLyricsSave").checked);
    SETTINGS.setSetting("lyricsLanguageMode", $("#suLyricsMode").value);
    SETTINGS.setSetting("lyricsLanguage", $("#suLyricsLanguage").value);
    SETTINGS.setSetting("autoAlternativeSources", $("#suAutoAlt").checked);
    SETTINGS.setSetting("autoFollowImports", $("#suAutoFollow").checked);
    SETTINGS.setSetting("autoDownloadFollows", $("#suFollowDl").checked);
    SETTINGS.setSetting("followInterval", $("#suFollowIv").value);
    SETTINGS.setSetting("newTrackBehavior", $("#suNewTracks").value);
    SETTINGS.setSetting("resumeDownloads", $("#suResumeDl").checked);
    SETTINGS.setSetting("autoInstallDependencies", $("#suAutoDeps").checked);
    SETTINGS.setSetting("dependencyCheckOnLaunch", $("#suDepCheck").checked);
    finishSetup();
    ytConfigPush().catch(() => {});
    maintainDependencies();
  });
}

// Follow management rows inside the Settings modal.
function renderFollowList() {
  const host = $("#setFollowList");
  if (!host) return;
  if (!follows.length) { host.innerHTML = `<div class="set-hint">No followed playlists yet.</div>`; return; }
  const pls = PL.getPlaylists();
  host.innerHTML = follows.map(f => `
    <div class="fl-row" title="${esc(f.url)}">
      <label class="fl-on" title="Enabled"><input type="checkbox" data-fl-on="${f.id}" ${f.enabled !== false ? "checked" : ""}></label>
      <span class="fl-name">${esc(f.title)}</span>
      <select class="sel fl-target" data-fl-target="${f.id}" title="Add new tracks to this playlist">
        ${pls.map(p => `<option value="${p.id}" ${f.playlistId === p.id ? "selected" : ""}>${esc(p.name)}</option>`).join("")}
        ${pls.some(p => p.id === f.playlistId) ? "" : `<option value="" selected>(playlist deleted)</option>`}
      </select>
      <label class="fl-dl" title="Auto-download new tracks to the library"><input type="checkbox" data-fl-dl="${f.id}" ${f.autoDownload ? "checked" : ""}> ${ic(IC.save)}</label>
      <button class="fl-x" data-fl-x="${f.id}" title="Unfollow">${IC.x}</button>
    </div>`).join("");
  const byId = (id) => follows.find(f => f.id === id);
  host.querySelectorAll("[data-fl-on]").forEach(el => el.addEventListener("change", e => { const f = byId(el.dataset.flOn); if (f) { f.enabled = e.target.checked; saveFollows(); renderPlaylists(); } }));
  host.querySelectorAll("[data-fl-target]").forEach(el => el.addEventListener("change", e => { const f = byId(el.dataset.flTarget); if (f && e.target.value) { f.playlistId = e.target.value; saveFollows(); renderPlaylists(); } }));
  host.querySelectorAll("[data-fl-dl]").forEach(el => el.addEventListener("change", e => { const f = byId(el.dataset.flDl); if (f) { f.autoDownload = e.target.checked; saveFollows(); } }));
  host.querySelectorAll("[data-fl-x]").forEach(el => el.addEventListener("click", async () => {
    if (!await askConfirm("Unfollow this playlist?", "Already-added tracks are kept.", "Unfollow")) return;
    follows = follows.filter(f => f.id !== el.dataset.flX);
    saveFollows(); renderFollowList(); renderPlaylists();
  }));
}

// Open/close the mobile sidebar overlay. Opening it closes any open modal so
// windows don't stack on top of each other ("suraffiche").
function toggleSidebar(force) {
  const open = force === undefined ? !document.body.classList.contains("side-open") : force;
  document.body.classList.toggle("side-open", open);
  $("#sideBackdrop").hidden = !open;
  if (open) closeAllModals();
}
// Close every modal/drawer overlay — the single "dismiss everything" used when a
// higher-priority window takes over, so nothing lingers behind it.
function closeAllModals() {
  document.querySelectorAll(".modal-backdrop:not([hidden])").forEach(m => { m.hidden = true; });
  if (typeof _extBusy !== "undefined") { /* leave a busy import running in bg */ }
}

// ─── Resizable panels (sidebar / Now-playing) ───────────────────────────────
// Pointer-drag the handles; the width lives in a CSS var and persists as a
// setting. Double-click a handle to reset that panel to its default width.
function wireResizer(handle, { min, max, def, setting, cssVar, widthFrom, panel }) {
  const el = $(handle);
  if (!el) return;
  const root = document.documentElement.style;
  let raf = 0, lastW = 0;
  el.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    el.setPointerCapture(e.pointerId);
    el.classList.add("dragging");
    document.body.classList.add("rs-dragging");
    // Keep the grab offset: the handle is 8px wide, and computing the width
    // from the raw pointer made the panel jump by up to 8px on press.
    // Measured on screen, not read from the setting: a capped drawer is
    // narrower than its saved width, and the drag must start from what is seen.
    const current = $(panel)?.getBoundingClientRect().width || def;
    const grab = widthFrom(e) - current;
    lastW = 0;
    const move = (ev) => {
      const w = Math.round(Math.min(max, Math.max(min, widthFrom(ev) - grab)));
      if (w === lastW) return;
      lastW = w;
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => root.setProperty(cssVar, `${w}px`));
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      el.classList.remove("dragging");
      document.body.classList.remove("rs-dragging");
      if (lastW) SETTINGS.setSetting(setting, lastW);
      updateNpPush(); // a new width can tip the drawer between push and overlay
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  });
  el.addEventListener("dblclick", () => {
    root.setProperty(cssVar, `${def}px`);
    SETTINGS.setSetting(setting, def);
    updateNpPush(); // a new width can tip the drawer between push and overlay
    flash("Panel width reset");
  });
}
function initResizers() {
  const shellGap = () => parseFloat(getComputedStyle(document.body).getPropertyValue("--shell-gap")) || 8;
  wireResizer("#sideResize", {
    min: 190, max: 480, def: 268, setting: "sideW", cssVar: "--side-w", panel: ".sidebar",
    widthFrom: (ev) => ev.clientX - shellGap(), // .app left padding
  });
  wireResizer("#npResize", {
    min: 250, max: 560, def: 330, setting: "npW", cssVar: "--np-w", panel: "#npPanel",
    widthFrom: (ev) => window.innerWidth - shellGap() - ev.clientX, // drawer is right-anchored
  });
}

// ─── Wire up ───
async function init() {
  hydrateIcons();
  // Publishes the distance from the viewport bottom to the player's TOP edge,
  // so the drawers can sit above it with the same 8px they use on every other
  // side. Publishing the player's HEIGHT was subtly wrong: getBoundingClientRect
  // returns the border box and excludes margins, while .player carries
  // `margin: 0 8px 8px` — and more on mobile, where the safe-area inset is added.
  // So `height + 8px` landed exactly ON the player's top edge and the drawers
  // touched it, with 8px everywhere else and nothing at the bottom.
  // Measuring the top edge folds the margin and the inset in, and a single
  // `+ 8px` in the CSS then gives the same gap on all four sides.
  (() => {
    const pl = document.querySelector(".player");
    const nav = document.querySelector(".nav-bar");
    if (!pl && !nav) return;
    let lastTop = -1;
    let lastNavBottom = -1;
    const publish = () => {
      if (pl) {
        const top = Math.round(window.innerHeight - pl.getBoundingClientRect().top);
        if (top !== lastTop) {
          lastTop = top;
          document.documentElement.style.setProperty("--player-top", top + "px");
        }
      }
      if (nav) {
        const bottom = Math.round(nav.getBoundingClientRect().bottom);
        if (bottom !== lastNavBottom) {
          lastNavBottom = bottom;
          document.documentElement.style.setProperty("--nav-bottom", bottom + "px");
        }
      }
    };
    publish();
    if (typeof ResizeObserver === "function") {
      if (pl) new ResizeObserver(publish).observe(pl);
      if (nav) new ResizeObserver(publish).observe(nav);
    }
    window.addEventListener("resize", publish);
  })();
  // Column layout follows the track list's own width. An observer on the element
  // catches every cause at once — window resize, sidebar collapse, the drawer
  // docking — without each of them having to remember to call it.
  // Observe .main (conteneur stable) plutôt que #trackList directement : la
  // liste voit sa largeur changer quand les classes narrow/icon-only se togglent,
  // ce qui redisparaît la RO → feedback loop (toggle → resize → toggle) —
  // l'oscillation "UI glitchée toutes les quelques secondes".
  (() => {
    updateNarrowClasses();
    const stable = document.querySelector(".main");
    if (typeof ResizeObserver === "function" && stable) {
      const ro = new ResizeObserver(() => updateNarrowClasses());
      ro.observe(stable);
      // La sidebar a son propre seuil (drag) ; son RO ne fait que lire, sans
      // réécrire les classes qui l'ont déclenché.
      const side = document.querySelector(".sidebar");
      if (side) new ResizeObserver(() => updateSideClasses()).observe(side);
    } else window.addEventListener("resize", updateNarrowClasses);
  })();
  await Promise.all([PL.initPlaylists(), SETTINGS.loadSettings(), loadOnline(), loadFollows(), loadDlBlock(), loadSuppressed(), loadDeclined(), loadHistory(), loadBlocked(), loadPlays()]);
  const followRepair = disableOrphanedFollows(follows, PL.getPlaylists());
  if (followRepair.changed) {
    follows = followRepair.follows;
    saveFollows();
  }
  await loadLibrary();
  // Tell the backend which folders it may delete inside, before anything can
  // ask it to. Resolve the actual writable download destination here too: an
  // empty fresh setting must register the default/fallback, not the empty string.
  if (IS_NATIVE) {
    const roots = [...folders, S().sharedTracksDir, ...PL.getPlaylists().map(playlist => playlist.downloadDir).filter(Boolean)].filter(Boolean);
    try {
      const downloadRoot = await invoke("yt_download_root", { dir: String(S().downloadDir || "") });
      if (downloadRoot) {
        roots.push(downloadRoot);
        // The Music/MusicPlayer destination is a source from the first launch,
        // including while empty. This also repairs older installs that lost it.
        if (!folders.includes(downloadRoot)) {
          folders.push(downloadRoot);
          await saveLibrary();
        }
      }
    }
    catch (e) { console.warn("[download root]", e); }
    try { if (roots.length) await invoke("register_roots", { paths: roots }); }
    catch (e) { console.warn("[roots]", e); }
  }
  await normalizeLibraryPaths();      // heal /home vs /var/home aliases + drop duplicates
  // A suppressed id whose "deleted" file is actually still there (deleted
  // elsewhere / restored) gets its memory lifted — health-based, so a ghost
  // library entry for a truly missing file keeps the id suppressed.
  if (suppressedSet.size) {
    // One pass over the library instead of one per suppressed id: this used to
    // allocate a fresh copy of every path AND run a regex over the whole library
    // for each id (50 ids × 5000 tracks = 250k regex runs before first paint).
    const byId = new Map();
    for (const t of library) {
      if (isOnline(t.path)) continue;
      const v = videoIdOf(t.path);
      if (!v) continue;
      let a = byId.get(v);
      if (!a) byId.set(v, a = []);
      a.push(t.path);
    }
    let lifted = 0;
    for (const id of [...suppressedSet]) {
      for (const p of byId.get(id) || []) {
        let st = -1;
        try { st = await invoke("fs_exists", { path: p }); } catch {}
        // Only a definite "yes" lifts the memory — an unreadable drive must not.
        if (st === 1 || st === true) { suppressedSet.delete(id); lifted++; break; }
      }
    }
    if (lifted) saveSuppressed();
  }
  _rebuildLocalIdx(); // videoId → local paths, for the suppression filter below
  // Suppressed ids (downloads deleted on purpose): their online entries leave
  // the library AND every playlist, or scans/adoption would undo the deletion.
  if (applySuppressedFilter()) await saveLibrary();
  if (IS_ANDROID && !folders.length) {
    // Give the permission dialog a moment, then adopt the shared Music folder.
    setTimeout(() => { addSource(ANDROID_MUSIC_DIR).catch(() => {}); }, 4000);
  }
  if (enrichLibrary()) saveLibrary();
  const relinked = relinkPlaylists(); // heal playlist paths after moved/re-added music
  if (relinked) flash(`Relinked ${relinked} moved track${relinked === 1 ? "" : "s"}`);

  if (!IS_NATIVE) {
    const banner = document.createElement("div");
    banner.className = "mock-banner";
    banner.textContent = "Browser preview (mock data, no audio). Run the app for real playback.";
    $(".main").prepend(banner);
    if (!library.length) { library = MOCK_TRACKS; folders = ["/demo"]; }
  }

  wireTrackList();
  initResizers();
  // Small screens (Android/narrow windows): the sidebar is an overlay behind ☰,
  // with a full-screen backdrop so a modal opened underneath can't bleed through.
  $("#sideToggle")?.addEventListener("click", () => toggleSidebar());
  $("#sideBackdrop").addEventListener("click", () => toggleSidebar(false));
  $(".sidebar").addEventListener("click", (e) => {
    if (window.innerWidth <= 700 && e.target.closest(".nav-item, .pl-row, .src-row")) toggleSidebar(false);
  });
  $("#pickBtn").addEventListener("click", pickFolder);
  $("#manualBtn").addEventListener("click", addManual);
  $("#rescanBtn").addEventListener("click", rescanAll);
  $("#navLibrary").addEventListener("click", showLibrary);
  $("#navHistory").addEventListener("click", showHistory);
  $("#navStats").addEventListener("click", showStats);
  $("#navYtFeed")?.addEventListener("click", showYtFeed);

  $("#playBtn").addEventListener("click", togglePlay);
  $("#nextBtn").addEventListener("click", next);
  $("#prevBtn").addEventListener("click", prev);
  $("#shuffleBtn").addEventListener("click", () => { shuffle = !shuffle; updateShuffleBtn(); if (shuffle) buildShuffle(curIndex); if (curIndex >= 0) schedulePreload(); renderNpPanel(); flash(shuffle ? "Shuffle on" : "Shuffle off"); });
  $("#repeatBtn").addEventListener("click", () => {
    repeatMode = repeatMode === "off" ? "all" : repeatMode === "all" ? "one" : "off";
    SETTINGS.setSetting("repeatDefault", repeatMode);
    updateRepeatBtn();
    if (curIndex >= 0) schedulePreload();
    flash(repeatMode === "off" ? "Repeat off" : repeatMode === "all" ? "Repeat all" : "Repeat one");
  });
  let _volT = null;
  const applyVolumePercent = value => {
    const level = clampVolumePercent(value);
    $("#volume").value = level;
    $("#volumePct").value = String(Math.round(level));
    $("#volume").style.setProperty("--fill", `${level}%`);
    invoke("set_volume", { level: volumeGainFromPercent(level) }).catch(() => {});
    clearTimeout(_volT); _volT = setTimeout(() => SETTINGS.setSetting("defaultVolume", level), 400);
    return level;
  };
  $("#volume").addEventListener("input", e => {
    applyVolumePercent(e.target.value);
  });
  $("#volumePct").addEventListener("input", e => { applyVolumePercent(e.target.value); });
  $("#volumePct").addEventListener("change", e => { applyVolumePercent(e.target.value); });

  $("#seek").addEventListener("input", () => {
    seeking = true;
    const seconds = Number($("#seek").value) || 0;
    $("#curTime").textContent = fmtDur(seconds);
  });
  // Sur le WebView Android, un tap direct sur la barre (ou un drag sans friction)
  // peut n'émettre QUE `change` (ou coalescer `input`+`change`). On écoute aussi
  // pointerup/pointercancel : le seek doit se faire même si `change` n'arrive pas,
  // et `seeking` doit toujours retomber à false.
  $("#seek").addEventListener("change", () => { void commitSeekSeconds($("#seek").value); });
  // Filet mobile : si le drag finit sans `change` (cas marginal), on seek quand même,
  // et libère `seeking` — sans ça la progress loop reste gelée indéfiniment.
  $("#seek").addEventListener("pointerup", async () => {
    if (!seeking) return;
    await commitSeekSeconds($("#seek").value);
  });
  $("#seek").addEventListener("pointercancel", () => { seeking = false; });

  // Debounced: each keystroke filters the whole library (a template string +
  // toLowerCase per track), then re-renders. On desktop that is a few ms; in the
  // Android WebView it is 25-50 ms per key, which is the "typing lags" feel.
  // 120 ms is below the perception threshold for a list update and collapses a
  // burst of typing into one pass.
  let _searchT = null;
  $("#search").addEventListener("input", e => {
    const raw = e.target.value;
    clearTimeout(_searchT);
    _searchT = setTimeout(() => runSearch(raw), 120);
  });
  function runSearch(raw) {
    const q = raw.trim().toLowerCase();
    selected.clear();
    if (!q) { refreshView(); return; }
    // Search WITHIN the current view (playlist / folder / library), all words
    // must match somewhere in title+artist+album.
    let scope = "library", list = library;
    if (active.type === "playlist") {
      const pl = PL.getPlaylists().find(p => p.id === active.id);
      if (pl) {
        const by = new Map(library.map(t => [t.path, t]));
        list = pl.paths.map(p => by.get(p) || ensureOnlineTrack(p)).filter(Boolean);
        scope = `“${pl.name}”`;
      }
    } else if (active.type === "source") {
      list = library.filter(t => inFolder(t, active.id));
      scope = baseName(active.id);
    }
    const words = q.split(/\s+/).filter(Boolean);
    const hits = list.filter(t => {
      const hay = `${t.title} ${t.artist} ${t.album}`.toLowerCase();
      return words.every(w => hay.includes(w));
    });
    setViewHead({ icon: IC.search, title: "Search", subtitle: `“${raw.trim()}” in ${scope} · ${hits.length} match${hits.length === 1 ? "" : "es"} — Enter searches YouTube` });
    renderTracks(hits);
  }
  // Enter: normal search, takes over the view.
  // Ctrl/Cmd+Enter: background search — the view stays put, the result parks in
  // the Activity drawer and opens on click. Several can ripen in parallel while
  // you keep listening.
  $("#search").addEventListener("keydown", e => {
    if (e.key !== "Enter") return;
    // Drop the pending local filter: otherwise typing fast and hitting Enter let
    // the debounced local search land AFTER the YouTube view and replace it.
    clearTimeout(_searchT);
    const q = e.target.value.trim();
    if (!q) return;
    if (e.ctrlKey || e.metaKey) {
      searchOnline(q, 0, true);
      e.target.value = "";
      flash(`Searching “${q}” in the background — result lands in Activity`);
    } else {
      searchOnline(q);
    }
  });

  $("#importPlaylistBtn")?.addEventListener("click", () => openImportPick());
  $("#npLyricsBtn")?.addEventListener("click", () => {
    lyricsState.open = !lyricsState.open;
    renderLyrics();
    if (lyricsState.open && curIndex >= 0 && !lyricsState.result && !lyricsState.loading) {
      const path = queue[curIndex], track = trackByPath(effectivePath(path)) || trackByPath(path) || ensureOnlineTrack(path);
      lyricsState.path = path;
      void lookupLyrics(track, path, { manual: true, show: true });
    }
  });
  $("#npAltBtn")?.addEventListener("click", () => { if (curIndex >= 0) void findAlternativeSource(queue[curIndex], { manual: true, play: true }); else flash("Nothing is playing"); });
  $("#pickClose").addEventListener("click", () => $("#pickModal").hidden = true);
  $("#pickModal").addEventListener("click", e => { if (e.target.id === "pickModal") $("#pickModal").hidden = true; });
  $("#pickYt").addEventListener("click", () => { $("#pickModal").hidden = true; openImport(); });
  document.querySelectorAll(".pick-kind-btn").forEach(btn => btn.addEventListener("click", () => setImportKind(btn.dataset.kind)));
  $("#songGo").addEventListener("click", submitSong);
  $("#songUrl").addEventListener("keydown", e => { if (e.key === "Enter") submitSong(); });
  $("#pickSp").addEventListener("click", () => { $("#pickModal").hidden = true; openExtImport(); });
  $("#extClose").addEventListener("click", () => { if (!_extBusy) $("#extModal").hidden = true; });
  $("#extModal").addEventListener("click", e => { if (e.target.id === "extModal" && !_extBusy) $("#extModal").hidden = true; });
  $("#extGo").addEventListener("click", runExtImport);
  $("#extCancel").addEventListener("click", () => { _extCancel = true; extStatus("Stopping…"); });
  $("#importClose").addEventListener("click", () => $("#importModal").hidden = true);
  $("#importModal").addEventListener("click", e => { if (e.target.id === "importModal") $("#importModal").hidden = true; });
  $("#plDetailClose").addEventListener("click", closePlaylistDetail);
  $("#plDetailModal").addEventListener("click", e => { if (e.target.id === "plDetailModal") closePlaylistDetail(); });
  $("#plDetailImport").addEventListener("click", () => importPlaylistDetail(true));
  $("#plVisualClose").addEventListener("click", closePlaylistVisuals);
  $("#plVisualCancel").addEventListener("click", closePlaylistVisuals);
  $("#plVisualModal").addEventListener("click", e => { if (e.target.id === "plVisualModal") closePlaylistVisuals(); });
  $("#plCoverMode").addEventListener("change", e => { if (_plVisualDraft) { _plVisualDraft.coverMode = e.target.value; void refreshPlaylistVisualPreview(); } });
  $("#plImageOpacity").addEventListener("input", e => { if (_plVisualDraft) { _plVisualDraft.imageOpacity = Number(e.target.value); void refreshPlaylistVisualPreview(); } });
  for (const [pickId, key, title] of [
    ["plCoverPick", "image", "Choose a playlist cover"], ["plBannerPick", "bannerImage", "Choose a playlist banner"],
    ["plFollowPick", "followImage", "Choose a follow indicator"], ["plLocalPick", "localImage", "Choose a local-storage indicator"],
  ]) $("#" + pickId).addEventListener("click", async () => {
    const path = await pickPlaylistImage(title);
    if (!_plVisualDraft || !path) return;
    _plVisualDraft[key] = path;
    if (key === "image") { _plVisualDraft.coverMode = "custom"; $("#plCoverMode").value = "custom"; }
    void refreshPlaylistVisualPreview();
  });
  for (const [clearId, key] of [["plCoverClear", "image"], ["plBannerClear", "bannerImage"], ["plFollowClear", "followImage"], ["plLocalClear", "localImage"]]) {
    $("#" + clearId).addEventListener("click", () => {
      if (!_plVisualDraft) return;
      _plVisualDraft[key] = "";
      if (key === "image" && _plVisualDraft.coverMode === "custom") { _plVisualDraft.coverMode = "first"; $("#plCoverMode").value = "first"; }
      void refreshPlaylistVisualPreview();
    });
  }
  $("#plVisualFolderPick").addEventListener("click", async () => {
    if (!_plVisualDraft) return;
    const path = await pickMusicDirectory(`Choose where “${_plVisualDraft.name}” stores mp3 files`, _plVisualDraft.downloadDir || S().downloadDir || "");
    if (path && _plVisualDraft) { _plVisualDraft.downloadDir = path; void refreshPlaylistVisualPreview(); }
  });
  $("#plVisualSave").addEventListener("click", async () => {
    const draft = _plVisualDraft;
    if (!draft) return;
    const settingsOpen = !$("#settingsModal").hidden;
    PL.setVisuals(draft.id, draft);
    PL.setDownloadDir(draft.id, draft.downloadDir);
    await PL.persist({ strict: true });
    closePlaylistVisuals(); renderPlaylists();
    if (active.type === "playlist" && active.id === draft.id) openPlaylist(draft.id);
    if (settingsOpen) openSettings();
    flash("Playlist appearance saved");
  });
  // Sources dropdown (topbar): toggle on click, delegated source actions,
  // close on source pick / outside click / Esc.
  $("#sourcesList")?.addEventListener("click", e => {
    const refreshBtn = closestEl(e.target, "[data-refresh]");
    if (refreshBtn) { e.stopPropagation(); rescanFolder(refreshBtn.dataset.refresh); return; }
    const removeBtn = closestEl(e.target, "[data-remove]");
    if (removeBtn) { e.stopPropagation(); removeSource(removeBtn.dataset.remove); return; }
    const row = closestEl(e.target, ".src-row[data-src]");
    if (row) { e.stopPropagation(); openSource(row.dataset.src); }
  });
  $("#sourcesList")?.addEventListener("keydown", e => {
    if (e.key !== "Enter" && e.key !== " ") return;
    if (closestEl(e.target, "button")) return;
    const row = closestEl(e.target, ".src-row[data-src]");
    if (!row) return;
    e.preventDefault();
    openSource(row.dataset.src);
  });
  $("#sourcesList")?.addEventListener("contextmenu", e => {
    const row = closestEl(e.target, ".src-row[data-src]");
    if (!row) return;
    e.preventDefault();
    openSourceCtx(e.clientX, e.clientY, row.dataset.src);
  });
  $("#navSources")?.addEventListener("click", e => {
    e.stopPropagation();
    const d = $("#srcDrop");
    if (!d) return;
    if (d.hidden) openSourcesDrop();
    else closeSourcesDrop();
  });
  document.addEventListener("click", e => {
    const d = $("#srcDrop");
    if (!d || d.hidden) return;
    const wrap = d.closest(".top-drop-wrap");
    const path = typeof e.composedPath === "function" ? e.composedPath() : [];
    const inside = (wrap && path.includes(wrap)) || !!closestEl(e.target, ".top-drop-wrap");
    if (!inside) closeSourcesDrop();
  });
  document.addEventListener("keydown", e => {
    if (e.key === "Escape") { const d = $("#srcDrop"); if (d && !d.hidden) closeSourcesDrop(); }
  });
  window.addEventListener("resize", positionSourcesDrop);
  $("#impFetch").addEventListener("click", impFetch);
  $("#impUrl").addEventListener("keydown", e => { if (e.key === "Enter") impFetch(); });

  $("#impAll").addEventListener("click", () => { document.querySelectorAll("#impList [data-imp]").forEach(c => c.checked = true); updateImpCount(); });
  $("#impNone").addEventListener("click", () => { document.querySelectorAll("#impList [data-imp]").forEach(c => c.checked = false); updateImpCount(); });
  $("#impList").addEventListener("change", updateImpCount);
  document.querySelectorAll('input[name="impFollow"]').forEach(input => input.addEventListener("change", updateImpCount));
  $("#impGo").addEventListener("click", impGo);
  $("#dlAction").addEventListener("click", dlStop);
  $("#dlRetry").addEventListener("click", dlRetry);
  $("#dlRetryBlocked").addEventListener("click", dlRetryBlocked);
  $("#dlToggle").addEventListener("click", () => { dlOpen = !dlOpen; if (dlOpen && npOpen && !npIsPinned()) toggleNpPanel(false); dlRender(); });
  $("#dlClose").addEventListener("click", () => { dlOpen = false; dlRender(); });

  sortMode = S().sortMode || "default";
  $("#sortSel").value = sortMode;
  $("#sortSel").addEventListener("change", e => { sortMode = e.target.value; SETTINGS.setSetting("sortMode", sortMode); refreshView(); });
  $("#listRefreshBtn")?.addEventListener("click", refreshActiveViewAction);

  document.querySelector(".now").addEventListener("click", () => toggleNpPanel());
  // Right-clicking the playing track (bottom bar or the Now Playing panel)
  // selects it and opens the SAME context menu as a playlist row — so the
  // current track can be downloaded/blocked/deleted without hunting for its
  // row in the list.
  const ctxOnPlaying = (e) => {
    const p = curIndex >= 0 ? queue[curIndex] : null;
    if (!p) return;
    e.preventDefault();
    selected.clear(); selected.add(p);
    anchorIdx = view.findIndex(t => t.path === p);
    refreshSelectionUI();
    openContextMenu(e.clientX, e.clientY);
  };
  document.querySelector(".now").addEventListener("contextmenu", ctxOnPlaying);
  for (const sel of ["#ovArt", "#ovTitle", "#ovSub", "#ovMeta"]) $(sel).addEventListener("contextmenu", ctxOnPlaying);
  $("#npClose")?.addEventListener("click", () => toggleNpPanel(false));
  $("#npPin")?.addEventListener("click", () => { SETTINGS.setSetting("npDocked", !S().npDocked); applyUiPrefs(); updateNpPush(); });
  document.querySelectorAll(".ss-toggle").forEach(el => el.addEventListener("click", () => {
    const key = el.dataset.coll;
    SETTINGS.setSetting(key, !S()[key]);
    applyUiPrefs();
  }));
  wireDialogs();
  wireCookieConsent();

  $("#settingsBtn").addEventListener("click", openSettings);
  $("#settingsClose").addEventListener("click", () => $("#settingsModal").hidden = true);
  $("#settingsModal").addEventListener("click", e => { if (e.target.id === "settingsModal") $("#settingsModal").hidden = true; });

  window.addEventListener("blur", () => document.body.classList.add("win-blur"));
  window.addEventListener("beforeunload", savePlayback); // best-effort save on close
  window.addEventListener("focus", () => document.body.classList.remove("win-blur"));

  // Never show the WebView's native right-click menu (Reload etc.) — custom
  // menus only; text fields keep their native copy/paste menu.
  document.addEventListener("contextmenu", e => { if (!e.target.closest("input, textarea")) e.preventDefault(); });
  // The page handles drag and drop itself (track reordering), so a file dropped
  // from Explorer would make WebView2 navigate to it and replace the whole app.
  for (const type of ["dragover", "drop"]) {
    document.addEventListener(type, e => {
      if (!e.dataTransfer?.types?.includes("Files")) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "none";
    });
  }
  document.addEventListener("keydown", e => {
    if (!isBrowserShortcut(e)) return;
    e.preventDefault();
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") { const box = $("#search"); box?.focus(); box?.select(); }
  }, true);

  document.addEventListener("click", e => { if (!e.target.closest("#ctxMenu") && e.target.dataset.more === undefined) closeCtx(); });
  // Capture-phase on document = fires for EVERY scroller, including the virtual
  // list's own high-frequency scroll. Check a cached reference first instead of
  // running a querySelector on each of those events.
  const _ctxEl = $("#ctxMenu");
  document.addEventListener("scroll", () => { if (_ctxEl && !_ctxEl.hidden) closeCtx(); }, true);
  document.addEventListener("keydown", e => {
    if (e.key !== "Escape") return;
    if (_dlgResolve) { dlgClose(_dlgHasInput ? null : false); return; }
    closeCtx(); $("#settingsModal").hidden = true; $("#importModal").hidden = true; const pm = $("#pickModal"); if (pm) pm.hidden = true;
    if (dlOpen) { dlOpen = false; dlRender(); return; }
    if (npOpen) toggleNpPanel(false);
  });

  renderPlaylists();
  applySettings();
  listenMediaEvents();
  listenDlEvents();
  startPolling();
  startProgressLoop();
  initSmoothScroll();
  showLibrary();
  await restorePlayback();   // restore last track (paused) where we left off
  resumeDownloads();         // re-queue downloads that hadn't finished

  wireSetup();
  if (IS_NATIVE && !S().setupDone) openSetup();
  else if (S().ytdlpPath || S().cookiesBrowser || S().ytdlpArgs || S().dependencyCheckOnLaunch) ytConfigPush().catch(() => {});
  maintainDependencies();
  checkUpdate();
  // An app left open for days must still update: check again every 6 h (the
  // install itself waits until nothing plays).
  setInterval(() => { if (!updateBusy) checkUpdate(); }, 6 * 60 * 60 * 1000);

  if (S().uiNpOpen) toggleNpPanel(true); // restore the up-next panel

  // Followed playlists: one check shortly after launch (let the app settle),
  // then periodically according to the configured interval.
  setTimeout(() => checkFollows(), 20000);
  setInterval(() => checkFollows(false, true), 15 * 60 * 1000);
  // New-tracks consent check (gated on Settings → Downloads → new tracks).
  setTimeout(() => checkForNewTracks(), 30000);

}

init().catch(e => console.error("[init] failed:", e));



