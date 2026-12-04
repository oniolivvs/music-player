// App settings: an in-memory object persisted via the generic store ("settings").
// loadSettings() is awaited once at startup; setSetting() persists immediately.

import { storeLoad, storeSave, storeSaveQuietly } from "./store.js";

export const THEMES = {
  dark:     { "--bg-0": "#0b0b0f", "--bg-1": "#111218", "--bg-2": "#171821", "--bg-3": "#1f212d", "--bg-4": "#292c3b", "--tx-1": "#f3f4f7", "--tx-2": "#a9adbc", "--tx-3": "#767b8d" },
  midnight: { "--bg-0": "#070c17", "--bg-1": "#0c1322", "--bg-2": "#121c30", "--bg-3": "#192640", "--bg-4": "#223354", "--tx-1": "#eef2fa", "--tx-2": "#a3b3cf", "--tx-3": "#6f809c" },
  black:    { "--bg-0": "#000000", "--bg-1": "#070709", "--bg-2": "#0e0f13", "--bg-3": "#16181f", "--bg-4": "#21242e", "--tx-1": "#f4f4f6", "--tx-2": "#a6a7b1", "--tx-3": "#70727c" },
  plum:     { "--bg-0": "#110b14", "--bg-1": "#18101d", "--bg-2": "#211627", "--bg-3": "#2b1d34", "--bg-4": "#372642", "--tx-1": "#f6f2f9", "--tx-2": "#bfaecd", "--tx-3": "#867496" },
  forest:   { "--bg-0": "#08100c", "--bg-1": "#0e1913", "--bg-2": "#14221a", "--bg-3": "#1c2e24", "--bg-4": "#253c2f", "--tx-1": "#eff6f2", "--tx-2": "#a4c0ae", "--tx-3": "#6c8675" },
};

export const ACCENTS = {
  violet: ["#8B5CF6", "#A78BFA"],
  green:  ["#1DB954", "#1ED760"],
  blue:   ["#3B82F6", "#60A5FA"],
  pink:   ["#EC4899", "#F472B6"],
  orange: ["#F59E0B", "#FBBF24"],
  red:    ["#EF4444", "#F87171"],
  teal:   ["#14B8A6", "#2DD4BF"],
};

const DEFAULTS = {
  accent: "violet",
  customAccentA: "#8B5CF6", // custom accent (accent: "custom") — base color
  customAccentB: "#A78BFA", // custom accent — hover / highlight color
  showArt: true,
  compactRows: false,
  animations: true,
  artworkTransitionMs: 500,
  smoothScroll: true,    // eased scrolling on lists/panels (Performance group)
  defaultVolume: 80,
  normalizeDefault: true,
  shuffleDefault: false,
  repeatDefault: "off", // off | all | one — the repeat button persists here
  notifyOnChange: true,
  trackClick: "single",  // play a track row on "single" click (default) or "double" click
  rpcEnabled: false,
  rpcClientId: "",
  rpcTarget: "auto",     // Discord app that shows the presence: auto (regular first) | discord | ptb | canary | all
  preloadNext: true,     // gapless: pre-queue the next track
  continueWithLibrary: false, // when a list ends (repeat off), keep playing library songs one at a time
  resumePlayback: true,  // on launch, restore the last track (paused) at its saved position
  resumeDownloads: true, // on launch, re-queue downloads that hadn't finished (yt-dlp continues .part files)
  historyLimit: 50,      // listening history size (0 = don't keep … up to 1000)
  rpcDelay: 0,           // Discord RPC: seconds to wait before showing a new track (debounces fast skips)
  rpcPauseClear: 0,      // Discord RPC: seconds after pausing before the presence is removed (0 = immediately)
  compactTopbar: false,  // slimmer top bar
  iconOnly: "auto",      // action buttons: "auto" (labels drop when the row is tight) | "always" | "never"
  hidePlNames: false,    // sidebar playlists show only the cover + counts
  topbarPad: 13,         // top bar vertical padding (px) — customizable height
  sliderImage: "",       // custom image for the slider thumb (the "pink dot"); empty = accent color
  thumbSize: 12,         // slider thumb diameter (px)
  pbPad: 17,             // player control icon size (px) — "Player icon size" slider
  downloadDir: "",       // empty = Music\MusicPlayer in the user folder (resolved by the backend)
  sharedTracksDir: "",   // optional central folder for tracks referenced by several playlists
  preferLocal: true,     // play the local file when an online track is downloaded
  autoSaveImports: false, // pre-tick "Save locally" in the import dialog
  autoFollowImports: false, // preselect Follow when importing an online playlist
  autoDownloadFollows: false, // new follows download future tracks automatically
  autoLyrics: false,       // look up captions/lyrics when a track starts or is added
  lyricsSaveLocal: false,  // persist .lrc/.vtt/.txt beside app data instead of memory only
  lyricsLanguageMode: "original", // original | custom
  lyricsLanguage: "fr",
  lyricsYoutubeCaptions: true,
  lyricsLrclib: true,
  autoAlternativeSources: false, // replace unavailable YouTube items with strict public matches
  newTrackBehavior: "ask", // new tracks in followed playlists: ask (propose once) | auto (download, no prompt) | off (manual only)
  searchLimit: 20,       // YouTube search result count
  spotifyClientId: "",  // optional Spotify Web API app credentials
  spotifyClientSecret: "",
  ytdlpPath: "",         // explicit yt-dlp binary; empty = auto-detect
  ytdlpArgs: "",         // optional validated download-only arguments
  dependencyCheckOnLaunch: false, // opt-in: native Rust YouTube engine runs without external binaries
  autoInstallDependencies: false, // opt-in: never silently download unsigned third-party tools at startup
  cookiesBrowser: "",    // --cookies-from-browser value; empty = off
  startOnBoot: false,    // launch the app automatically at login (OS autostart; source of truth is the autostart plugin)
  setupDone: false,      // first-run wizard completed
  updateMode: "auto",    // auto (install by itself once idle) | ask (propose) | off
  followInterval: "6h",  // follow checks: launch (startup only) | 1h | 6h | 24h
  followIntervalMinutes: 360, // used when followInterval is "custom"
  sortMode: "default",   // default | title | title-desc | artist | album | dur | dur-desc
  theme: "dark",         // key of THEMES, or "custom"
  customBg: "#0b0b0f",   // custom theme: window background
  customPanel: "#111218",// custom theme: panel base (shades derived)
  customText: "#f3f4f7", // custom theme: text (secondary shades derived)
  radius: 12,            // corner radius (px) of panels/rows
  uiScale: 100,          // UI zoom %
  bgTextMode: "auto",    // text on wallpaper: auto (detect brightness) | light | dark
  // Interface: hide/arrange elements
  uiSources: true,       // show the Sources section
  uiSrcButtons: true,    // show "Add folder…" / "Enter a path manually"
  uiPlaylists: true,     // show the Playlists section
  uiImportBtn: true,     // show the dedicated Import playlist hot-bar action
  uiSortSel: true,       // show the sort selector
  uiNavHistory: true,    // show Recent in the top navigation
  uiNavStats: true,      // show Stats in the top navigation
  uiNavYtFeed: true,     // show YouTube in the top navigation
  uiPlayerShuffle: true, // show Shuffle in the player controls
  uiPlayerRepeat: true,  // show Repeat in the player controls
  uiPlayerVolume: true,  // show the volume control
  uiPlayerProgress: true, // show the song progress row
  uiPlayerNow: true,     // show current-track info in the player
  uiLayout: "balanced",  // balanced | focus | compact
  collSources: false,    // Sources section collapsed
  collPlaylists: false,  // Playlists section collapsed
  colAlbum: true,        // show the Album column in the track list
  colDur: true,          // show the Duration column in the track list
  npDocked: true,        // Up-next panel docked as a side column by default
  npDockModeVersion: 1,  // migrate older installs to the new anchored default once
  uiNpOpen: false,       // Up-next panel open (restored at launch)
  sideW: 268,            // sidebar width (px) — drag the handle on its right edge
  recoEnabled: true,     // Show a "For you" recommendation rail on the library home page
  ytFeedEnabled: true,   // YouTube home tab (personal feed) in the top navigation bar
  ytFeedSections: "forYou,trending,current,history", // feed sections, in display order
  ytFeedRegion: "",      // trending region code ("" = default/global)
  ytFeedLimit: 12,       // tracks fetched per online feed section (1-50)
  npW: 330,              // Now-playing panel width (px) — drag its left edge
  ytView: "grid",        // YouTube results on desktop: grid (mini-YouTube cards) | list
  ytViewTouch: "list",   // YouTube results on phones/touch: rows read better + 40px covers
  ytIncludeVideos: true, // search bar returns YouTube videos
  ytIncludePlaylists: true, // search bar also returns YouTube playlists
  playlistPreviewCount: 25, // tracks shown in the playlist detail window (1..200)
  downloadQuality: "best",  // mp3/m4a bitrate cap: best | 320 | 256 | 192 | 128
  dlConcurrency: 3,      // simultaneous invoke("yt_download") calls the queue pump runs (1-4)
  shuffleSearchOnly: false, // false = shuffle the whole playlist/library scope after a filtered pick
  shuffleSearchScopeVersion: 2, // migrate older installs that defaulted to result-only shuffle
  storageCapMb: 0,       // max MB of audio a source folder may hold (0 = unlimited)
  showBlocked: false,    // reveal blocked tracks (greyed) instead of hiding them
  bgImage: "",           // custom background: URL or local file path
  artworkTheme: false,    // derive the wallpaper and colors from Now Playing artwork
  bgBlur: 18,            // px of blur on the background image
  bgDim: 45,             // % darkening of the background image
  panelAlpha: 85,        // % opacity of panels when a background is set
};

let _s = { ...DEFAULTS };

export function normalizeArtworkTransitionMs(value) {
  const numeric = Number(value);
  if (!Number.isFinite(numeric)) return DEFAULTS.artworkTransitionMs;
  return Math.min(5000, Math.max(0, Math.round(numeric)));
}

export function resetSettings() {
  _s = { ...DEFAULTS };
  void storeSaveQuietly("settings", JSON.stringify(_s));
  return _s;
}

export async function loadSettings() {
  const raw = await storeLoad("settings");
  if (raw) {
    try {
      const parsed = JSON.parse(raw);
      let needsSave = false;
      // Remove account/cloud-sync data from older builds. The app is local-first
      // now; discard stale OAuth material instead of carrying it in memory or
      // writing it back to the settings store.
      for (const key of ["gdriveClientId", "gdriveClientSecret", "gdriveTokens", "syncAuto", "syncAt"]) {
        if (Object.prototype.hasOwnProperty.call(parsed, key)) { delete parsed[key]; needsSave = true; }
      }
      // Older builds defaulted to result-only shuffle. Move those installs to
      // the library/playlist scope once, while keeping the setting editable.
      if (parsed && parsed.shuffleSearchOnly === true && parsed.shuffleSearchScopeVersion !== 2) {
        parsed.shuffleSearchOnly = false;
        parsed.shuffleSearchScopeVersion = 2;
        needsSave = true;
      }
      // The Now Playing panel is anchored by default now that its header pin
      // control is gone. Migrate older installs once, while preserving a later
      // explicit choice made from Settings.
      if (parsed && parsed.npDockModeVersion !== 1) {
        parsed.npDocked = true;
        parsed.npDockModeVersion = 1;
        needsSave = true;
      }
      const transitionMs = normalizeArtworkTransitionMs(parsed.artworkTransitionMs);
      if (transitionMs !== parsed.artworkTransitionMs) needsSave = true;
      parsed.artworkTransitionMs = transitionMs;
      _s = { ...DEFAULTS, ...parsed };
      if (needsSave) void storeSaveQuietly("settings", JSON.stringify(_s));
    } catch {}
  }
  return _s;
}

export function getSettings() { return _s; }

export async function replaceSettings(values) {
  const incoming = values && typeof values === "object" && !Array.isArray(values) ? values : {};
  const known = Object.fromEntries(Object.entries(incoming).filter(([key]) => Object.hasOwn(DEFAULTS, key)));
  // Backups may come from an older release and legitimately omit newer keys.
  // Preserve the current value for every unspecified setting instead of
  // silently resetting it to the factory default.
  _s = { ..._s, ...known };
  _s.artworkTransitionMs = normalizeArtworkTransitionMs(_s.artworkTransitionMs);
  await storeSave("settings", JSON.stringify(_s));
  return _s;
}

let _saveTimer = null;
export function setSetting(key, value) {
  if (key === "artworkTransitionMs") value = normalizeArtworkTransitionMs(value);
  if (_s[key] === value) return;
  _s[key] = value;
  clearTimeout(_saveTimer);
  _saveTimer = setTimeout(() => {
    void storeSaveQuietly("settings", JSON.stringify(_s));
  }, 100);
}
