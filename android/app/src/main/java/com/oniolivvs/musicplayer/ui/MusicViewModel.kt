package com.oniolivvs.musicplayer.ui

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.oniolivvs.musicplayer.MusicPlayerApp
import com.oniolivvs.musicplayer.data.CloudSyncManager
import com.oniolivvs.musicplayer.model.AppSettings
import com.oniolivvs.musicplayer.model.AppTab
import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.DownloadProgress
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.HistoryEntry
import com.oniolivvs.musicplayer.model.LyricsState
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.PlaylistHit
import com.oniolivvs.musicplayer.model.PlaylistImportResult
import com.oniolivvs.musicplayer.model.SearchBundle
import com.oniolivvs.musicplayer.model.SortMode
import com.oniolivvs.musicplayer.model.SyncSnapshot
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.normKey
import com.oniolivvs.musicplayer.model.todayDayKey
import com.oniolivvs.musicplayer.player.PlayerController
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.theme.MusicPalette
import com.oniolivvs.musicplayer.ui.theme.defaultPaletteForAccent
import com.oniolivvs.musicplayer.ui.theme.extractArtworkPalette
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.UUID

data class MainUiState(
    val activeTab: AppTab = AppTab.LIBRARY,
    val settings: AppSettings = AppSettings(),
    val palette: MusicPalette = MusicPalette(),
    val localTracks: List<Track> = emptyList(),
    val onlineTracks: Map<String, Track> = emptyMap(),
    val libraryQuery: String = "",
    val sortMode: SortMode = SortMode.DEFAULT,
    val favoritesOnly: Boolean = false,
    val scanningLibrary: Boolean = false,
    val playlists: List<Playlist> = emptyList(),
    val selectedPlaylistId: String? = null,
    val favorites: FavoritesStore = FavoritesStore(),
    val plays: Map<String, PlayStat> = emptyMap(),
    val dailyStats: Map<String, DailyListeningStat> = emptyMap(),
    val history: List<HistoryEntry> = emptyList(),
    val lyrics: LyricsState = LyricsState(),
    val ytQuery: String = "",
    val ytLoading: Boolean = false,
    val ytError: String? = null,
    val ytResults: SearchBundle = SearchBundle(),
    val ytSearchHistory: List<String> = emptyList(),
    val playlistPreview: PlaylistImportResult? = null,
    val playlistPreviewLoading: Boolean = false,
    val downloads: Map<String, DownloadProgress> = emptyMap(),
    val hasGithubToken: Boolean = false,
    val syncing: Boolean = false,
    val syncStatus: String = "",
    val nowPlayingOpen: Boolean = false,
    val toastMessage: String? = null,
) {
    /** Unified library: local + downloaded + saved online tracks (downloaded local wins over online stub). */
    val allTracks: List<Track>
        get() {
            val merged = LinkedHashMap<String, Track>()
            for (t in localTracks) merged[normKey(t.path)] = t
            for ((_, t) in onlineTracks) {
                val k = normKey(t.path)
                val existing = merged[k]
                if (existing == null) {
                    merged[k] = t
                } else if (existing.thumbnail.isBlank() && t.thumbnail.isNotBlank()) {
                    merged[k] = existing.copy(thumbnail = t.thumbnail)
                }
            }
            return merged.values.toList()
        }

    val trackIndex: Map<String, Track>
        get() = allTracks.associateBy { normKey(it.path) }

    val filteredLibrary: List<Track>
        get() {
            val base = allTracks.filter { tr ->
                val matchesFav = !favoritesOnly || favorites.isFavorite(tr.path)
                val q = libraryQuery.trim().lowercase()
                val matchesQ = q.isEmpty() ||
                    tr.displayTitle.lowercase().contains(q) ||
                    tr.displayArtist.lowercase().contains(q) ||
                    tr.displayAlbum.lowercase().contains(q)
                matchesFav && matchesQ
            }
            return when (sortMode) {
                SortMode.DEFAULT -> base
                SortMode.TITLE -> base.sortedBy { it.displayTitle.lowercase() }
                SortMode.ARTIST -> base.sortedBy { it.displayArtist.lowercase() }
                SortMode.RECENT -> base.sortedByDescending { plays[it.path]?.count ?: 0L }
                SortMode.DURATION -> base.sortedByDescending { it.durationSecs }
            }
        }

    val quickPicks: List<Track>
        get() {
            val idx = trackIndex
            val favs = favorites.global.mapNotNull { idx[normKey(it)] }
            val topPlayed = plays.entries
                .sortedByDescending { it.value.count }
                .mapNotNull { idx[normKey(it.key)] }
            val recent = history.mapNotNull { idx[normKey(it.path)] }
            return (favs + topPlayed + recent + allTracks)
                .distinctBy { normKey(it.path) }
                .take(10)
        }
}

class MusicViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as MusicPlayerApp
    private val store = app.store
    private val scanner = app.scanner
    private val yt = app.youTubeClient
    private val lyricsRepo = app.lyricsRepository
    private val cloudSync = app.cloudSyncManager

    private val _ui = MutableStateFlow(MainUiState())
    val ui: StateFlow<MainUiState> = _ui.asStateFlow()

    val playerController = PlayerController(
        context = app,
        onTrackChanged = { track -> onActiveTrackChanged(track) },
        onError = { msg -> showToast("Playback: $msg") },
    )
    val playerState: StateFlow<PlayerUiState> = playerController.state

    private var activeTrackPath: String = ""
    private var activeTrackAccumSecs: Double = 0.0
    private var activeTrackPlayLogged: Boolean = false
    private var lastPaletteArtUri: String? = null

    init {
        playerController.connect()
        loadInitialState()
        startListeningStatsLoop()
    }

    override fun onCleared() {
        playerController.release()
        super.onCleared()
    }

    private fun loadInitialState() {
        viewModelScope.launch(Dispatchers.IO) {
            val settings = store.loadSettings()
            val playlists = store.loadPlaylists()
            val online = store.loadOnlineTracks()
            val favs = store.loadFavorites()
            val plays = store.loadPlays()
            val daily = store.loadDailyStats()
            val history = store.loadHistory()
            val searchHist = store.loadSearchHistory()
            val hasToken = store.hasGithubToken()
            val syncMeta = store.loadSyncMeta()

            _ui.update {
                it.copy(
                    settings = settings,
                    palette = defaultPaletteForAccent(settings.accent),
                    playlists = playlists,
                    onlineTracks = online,
                    favorites = favs,
                    plays = plays,
                    dailyStats = daily,
                    history = history,
                    ytSearchHistory = searchHist,
                    hasGithubToken = hasToken,
                    syncStatus = syncMeta.lastSummary,
                )
            }
            rescanLocalLibrary(silent = true)
        }
    }

    fun rescanLocalLibrary(silent: Boolean = false) {
        viewModelScope.launch {
            _ui.update { it.copy(scanningLibrary = true) }
            val scanned = scanner.scanAll()
            _ui.update { it.copy(localTracks = scanned, scanningLibrary = false) }
            if (!silent) {
                showToast("Scanned ${scanned.size} local audio tracks")
            }
        }
    }

    private fun startListeningStatsLoop() {
        viewModelScope.launch {
            var tickCounter = 0
            while (isActive) {
                delay(1000L)
                val ps = playerState.value
                val track = ps.currentTrack
                if (ps.isPlaying && !ps.isBuffering && track != null) {
                    if (track.path != activeTrackPath) {
                        activeTrackPath = track.path
                        activeTrackAccumSecs = 0.0
                        activeTrackPlayLogged = false
                    }
                    activeTrackAccumSecs += 1.0
                    val dur = (ps.durationMs / 1000.0).coerceAtLeast(track.durationSecs.toDouble())
                    val threshold = if (dur > 0.0) (dur * 0.30).coerceIn(3.0, 10.0) else 10.0

                    val day = todayDayKey()
                    val shouldCountPlay = !activeTrackPlayLogged && activeTrackAccumSecs >= threshold
                    if (shouldCountPlay) {
                        activeTrackPlayLogged = true
                    }

                    _ui.update { cur ->
                        val prevPlay = cur.plays[track.path] ?: PlayStat()
                        val updatedPlay = prevPlay.copy(
                            count = prevPlay.count + if (shouldCountPlay) 1L else 0L,
                            secs = prevPlay.secs + 1.0,
                            last = System.currentTimeMillis(),
                        )
                        val prevDay = cur.dailyStats[day] ?: DailyListeningStat()
                        val updatedDay = prevDay.copy(
                            plays = prevDay.plays + if (shouldCountPlay) 1L else 0L,
                            secs = prevDay.secs + 1.0,
                        )
                        cur.copy(
                            plays = cur.plays + (track.path to updatedPlay),
                            dailyStats = cur.dailyStats + (day to updatedDay),
                        )
                    }

                    tickCounter++
                    if (shouldCountPlay || tickCounter % 15 == 0) {
                        persistStatsAsync()
                    }
                }
            }
        }
    }

    private fun persistStatsAsync() {
        val snapPlays = _ui.value.plays
        val snapDaily = _ui.value.dailyStats
        viewModelScope.launch(Dispatchers.IO) {
            store.savePlays(snapPlays)
            store.saveDailyStats(snapDaily)
        }
    }

    private fun onActiveTrackChanged(track: Track) {
        activeTrackPath = track.path
        activeTrackAccumSecs = 0.0
        activeTrackPlayLogged = false

        // Record history
        val entry = HistoryEntry(path = track.path, at = System.currentTimeMillis())
        _ui.update { cur ->
            val updatedHist = (listOf(entry) + cur.history.filterNot { it.path == track.path }).take(200)
            cur.copy(history = updatedHist)
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.saveHistory(_ui.value.history)
        }

        // Dynamic artwork palette extraction
        refreshDynamicPalette(track.artworkUri)

        // Auto-fetch lyrics if enabled
        if (_ui.value.settings.autoLyrics) {
            loadLyrics(track, forceRefresh = false)
        }
    }

    private fun refreshDynamicPalette(artworkUri: String?) {
        val settings = _ui.value.settings
        if (!settings.artworkTheme) {
            lastPaletteArtUri = null
            _ui.update { it.copy(palette = defaultPaletteForAccent(settings.accent)) }
            return
        }
        if (artworkUri == lastPaletteArtUri && artworkUri != null) return
        lastPaletteArtUri = artworkUri
        viewModelScope.launch {
            val extracted = extractArtworkPalette(app, artworkUri, settings.accent)
            _ui.update { it.copy(palette = extracted) }
        }
    }

    // ─── Navigation & UI controls ────────────────────────────────────────────

    fun selectTab(tab: AppTab) = _ui.update { it.copy(activeTab = tab) }
    fun setNowPlayingOpen(open: Boolean) {
        _ui.update { it.copy(nowPlayingOpen = open) }
        if (open) {
            playerState.value.currentTrack?.let { tr ->
                if (_ui.value.lyrics.trackPath != tr.path && !_ui.value.lyrics.loading) {
                    loadLyrics(tr, forceRefresh = false)
                }
            }
        }
    }
    fun setLibraryQuery(q: String) = _ui.update { it.copy(libraryQuery = q) }
    fun setSortMode(mode: SortMode) = _ui.update { it.copy(sortMode = mode) }
    fun toggleFavoritesFilter() = _ui.update { it.copy(favoritesOnly = !it.favoritesOnly) }
    fun openPlaylist(playlistId: String?) = _ui.update { it.copy(selectedPlaylistId = playlistId) }

    fun showToast(msg: String) {
        _ui.update { it.copy(toastMessage = msg) }
        viewModelScope.launch {
            delay(2800L)
            _ui.update { if (it.toastMessage == msg) it.copy(toastMessage = null) else it }
        }
    }

    // ─── Playback actions ────────────────────────────────────────────────────

    fun playList(tracks: List<Track>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (tracks.isEmpty()) return
        // Ensure any online track being played is cached in online metadata so history/stats know its title
        val newOnline = tracks.filter { it.path.startsWith("yt:") }
        if (newOnline.isNotEmpty()) {
            rememberOnlineTracks(newOnline)
        }
        playerController.playTracks(tracks, startIndex, shuffle)
    }

    fun playSingleTrack(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        playerController.playTracks(listOf(track), 0, shuffle = false)
    }

    fun playNext(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        playerController.playNext(track)
        showToast("Playing next: ${track.displayTitle}")
    }

    private fun rememberOnlineTracks(tracks: List<Track>) {
        _ui.update { cur ->
            val next = cur.onlineTracks.toMutableMap()
            for (t in tracks) {
                if (t.path.startsWith("yt:")) {
                    next[t.path] = t
                }
            }
            cur.copy(onlineTracks = next)
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.saveOnlineTracks(_ui.value.onlineTracks)
        }
    }

    fun saveOnlineTrackToLibrary(track: Track) {
        rememberOnlineTracks(listOf(track))
        showToast("Saved to library: ${track.displayTitle}")
    }

    // ─── Favorites & Playlists ───────────────────────────────────────────────

    fun toggleFavorite(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        val updated = _ui.value.favorites.toggleGlobal(track.path)
        _ui.update { it.copy(favorites = updated) }
        viewModelScope.launch(Dispatchers.IO) { store.saveFavorites(updated) }
    }

    fun createPlaylist(name: String, initialTracks: List<Track> = emptyList(), sourceUrl: String? = null) {
        val clean = name.trim()
        if (clean.isEmpty()) return
        if (initialTracks.isNotEmpty()) rememberOnlineTracks(initialTracks)
        val pl = Playlist(
            id = "pl-" + UUID.randomUUID().toString().replace("-", "").take(10),
            name = clean,
            paths = initialTracks.map { it.path },
            sourceUrl = sourceUrl,
        )
        val next = listOf(pl) + _ui.value.playlists
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
        showToast("Created playlist \"$clean\"")
    }

    fun renamePlaylist(playlistId: String, newName: String) {
        val clean = newName.trim()
        if (clean.isEmpty()) return
        val next = _ui.value.playlists.map { if (it.id == playlistId) it.copy(name = clean) else it }
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
    }

    fun deletePlaylist(playlistId: String) {
        val next = _ui.value.playlists.filterNot { it.id == playlistId }
        _ui.update {
            it.copy(
                playlists = next,
                selectedPlaylistId = if (it.selectedPlaylistId == playlistId) null else it.selectedPlaylistId,
            )
        }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
        showToast("Playlist deleted")
    }

    fun addTrackToPlaylist(playlistId: String, track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        val targetKey = normKey(track.path)
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId) pl
            else if (pl.paths.any { normKey(it) == targetKey }) pl
            else pl.copy(paths = pl.paths + track.path)
        }
        val plName = next.firstOrNull { it.id == playlistId }?.name.orEmpty()
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
        showToast("Added to \"$plName\"")
    }

    fun removeTrackFromPlaylist(playlistId: String, index: Int) {
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId || index !in pl.paths.indices) pl
            else pl.copy(paths = pl.paths.toMutableList().apply { removeAt(index) })
        }
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
    }

    fun moveTrackInPlaylist(playlistId: String, fromIndex: Int, toIndex: Int) {
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId || fromIndex !in pl.paths.indices || toIndex !in pl.paths.indices || fromIndex == toIndex) {
                pl
            } else {
                val list = pl.paths.toMutableList()
                val item = list.removeAt(fromIndex)
                list.add(toIndex, item)
                pl.copy(paths = list)
            }
        }
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
    }

    // ─── YouTube Search, Playlist Import & Offline Downloads ─────────────────

    fun setYouTubeQuery(q: String) = _ui.update { it.copy(ytQuery = q) }

    fun searchYouTube(rawQuery: String = _ui.value.ytQuery) {
        val query = rawQuery.trim()
        if (query.isEmpty()) return

        // Direct YouTube playlist URL pasted into search bar -> open playlist import preview!
        if (YouTubeClient.extractPlaylistId(query) != null && query.contains("list=")) {
            previewYouTubePlaylist(query)
            return
        }

        // Direct YouTube video URL pasted -> resolve & play immediately!
        if (query.contains("youtu.be/") || query.contains("youtube.com/watch")) {
            val vid = YouTubeClient.extractVideoId(query)
            if (vid != null) {
                viewModelScope.launch {
                    _ui.update { it.copy(ytLoading = true, ytError = null) }
                    val res = runCatching {
                        kotlinx.coroutines.withContext(Dispatchers.IO) {
                            yt.fetchPlayerBlocking(vid, forceRefresh = false)
                        }
                    }
                    res.onSuccess { info ->
                        val track = Track(
                            path = "yt:$vid",
                            title = info.title,
                            artist = info.artist,
                            durationSecs = info.durationSecs,
                            thumbnail = "https://i.ytimg.com/vi/$vid/hqdefault.jpg",
                        )
                        _ui.update {
                            it.copy(
                                ytLoading = false,
                                ytResults = SearchBundle(videos = listOf(track)),
                            )
                        }
                        playSingleTrack(track)
                    }.onFailure { err ->
                        _ui.update { it.copy(ytLoading = false, ytError = err.localizedMessage ?: "Failed to load video") }
                    }
                }
                return
            }
        }

        val updatedHist = (listOf(query) + _ui.value.ytSearchHistory.filterNot { it.equals(query, ignoreCase = true) }).take(15)
        _ui.update { it.copy(ytQuery = query, ytLoading = true, ytError = null, ytSearchHistory = updatedHist) }
        viewModelScope.launch(Dispatchers.IO) { store.saveSearchHistory(updatedHist) }

        viewModelScope.launch {
            yt.search(query)
                .onSuccess { bundle ->
                    _ui.update { it.copy(ytLoading = false, ytResults = bundle, ytError = null) }
                }
                .onFailure { err ->
                    _ui.update { it.copy(ytLoading = false, ytError = err.localizedMessage ?: "YouTube search failed") }
                }
        }
    }

    fun previewYouTubePlaylist(urlOrId: String) {
        _ui.update { it.copy(playlistPreviewLoading = true, ytError = null) }
        viewModelScope.launch {
            yt.importPlaylist(urlOrId)
                .onSuccess { result ->
                    _ui.update { it.copy(playlistPreviewLoading = false, playlistPreview = result) }
                }
                .onFailure { err ->
                    _ui.update {
                        it.copy(
                            playlistPreviewLoading = false,
                            ytError = err.localizedMessage ?: "Could not load playlist",
                        )
                    }
                }
        }
    }

    fun dismissPlaylistPreview() = _ui.update { it.copy(playlistPreview = null) }

    fun importPreviewedPlaylist(result: PlaylistImportResult) {
        createPlaylist(result.title, result.tracks, sourceUrl = result.url)
        _ui.update { it.copy(playlistPreview = null) }
    }

    fun downloadTrackOffline(track: Track) {
        val vid = track.videoId ?: return
        if (_ui.value.downloads[vid]?.done == false && _ui.value.downloads[vid]?.error == null) {
            return // already downloading
        }
        rememberOnlineTracks(listOf(track))
        _ui.update {
            it.copy(
                downloads = it.downloads + (vid to DownloadProgress(vid, track.displayTitle, 0f, "Connecting…"))
            )
        }
        viewModelScope.launch {
            yt.downloadAudio(track, scanner.downloadsDir) { frac ->
                _ui.update { cur ->
                    val existing = cur.downloads[vid] ?: return@update cur
                    cur.copy(
                        downloads = cur.downloads + (vid to existing.copy(
                            fraction = frac,
                            status = "Downloading ${(frac * 100).toInt()}%",
                        ))
                    )
                }
            }.onSuccess { file ->
                val offlineTrack = track.copy(localFile = file.absolutePath)
                _ui.update { cur ->
                    val nextLocal = (listOf(offlineTrack) + cur.localTracks.filterNot { normKey(it.path) == normKey(track.path) })
                    cur.copy(
                        localTracks = nextLocal,
                        downloads = cur.downloads + (vid to DownloadProgress(vid, track.displayTitle, 1f, "Saved offline", done = true)),
                    )
                }
                showToast("Downloaded offline: ${track.displayTitle}")
            }.onFailure { err ->
                _ui.update { cur ->
                    cur.copy(
                        downloads = cur.downloads + (vid to DownloadProgress(
                            vid,
                            track.displayTitle,
                            0f,
                            "Failed",
                            done = false,
                            error = err.localizedMessage ?: "Download failed",
                        ))
                    )
                }
                showToast("Download failed: ${err.localizedMessage ?: "error"}")
            }
        }
    }

    // ─── Lyrics ──────────────────────────────────────────────────────────────

    fun loadLyrics(track: Track, forceRefresh: Boolean = false) {
        _ui.update {
            it.copy(
                lyrics = LyricsState(
                    loading = true,
                    trackPath = track.path,
                    statusMessage = "Searching LRCLIB…",
                )
            )
        }
        viewModelScope.launch {
            val state = lyricsRepo.fetchLyrics(track, forceRefresh)
            _ui.update { cur ->
                // Guard against stale response if user skipped tracks while loading
                if (playerState.value.currentTrack?.path == track.path || cur.lyrics.trackPath == track.path) {
                    cur.copy(lyrics = state)
                } else {
                    cur
                }
            }
        }
    }

    // ─── Settings & Cloud Sync (Windows-compatible GitHub Gist) ──────────────

    fun setArtworkTheme(enabled: Boolean) {
        updateSettings { it.copy(artworkTheme = enabled) }
        refreshDynamicPalette(playerState.value.currentTrack?.artworkUri)
    }

    fun setNormalize(enabled: Boolean) {
        updateSettings { it.copy(normalizeDefault = enabled) }
        playerController.setNormalization(enabled)
    }

    fun setAutoLyrics(enabled: Boolean) {
        updateSettings { it.copy(autoLyrics = enabled) }
    }

    fun setAccent(accentKey: String) {
        updateSettings { it.copy(accent = accentKey) }
        if (!_ui.value.settings.artworkTheme || playerState.value.currentTrack?.artworkUri.isNullOrBlank()) {
            _ui.update { it.copy(palette = defaultPaletteForAccent(accentKey)) }
        }
    }

    private fun updateSettings(transform: (AppSettings) -> AppSettings) {
        val next = transform(_ui.value.settings).copy(settingsUpdatedAt = System.currentTimeMillis())
        _ui.update { it.copy(settings = next) }
        viewModelScope.launch(Dispatchers.IO) { store.saveSettings(next) }
    }

    fun saveGithubToken(token: String) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                store.saveGithubToken(token)
            }.onSuccess {
                _ui.update { it.copy(hasGithubToken = true) }
                updateSettings { it.copy(syncGithubEnabled = true) }
                showToast("GitHub token saved securely in Android Keystore")
            }.onFailure { err ->
                showToast(err.localizedMessage ?: "Invalid GitHub token")
            }
        }
    }

    fun clearGithubToken() {
        viewModelScope.launch(Dispatchers.IO) {
            store.clearGithubToken()
            _ui.update { it.copy(hasGithubToken = false, syncStatus = "") }
            updateSettings { it.copy(syncGithubEnabled = false, syncGithubGistId = "") }
            showToast("GitHub token removed")
        }
    }

    fun syncNowWithGithub() {
        if (_ui.value.syncing) return
        _ui.update { it.copy(syncing = true, syncStatus = "Syncing with GitHub Gist…") }
        viewModelScope.launch(Dispatchers.IO) {
            val token = store.loadGithubToken()
            if (token.isNullOrBlank()) {
                _ui.update { it.copy(syncing = false, syncStatus = "Add a GitHub Personal Access Token (gist scope) first.") }
                return@launch
            }
            val cur = _ui.value
            val meta = CloudSyncManager.absorbLocalDaily(store.loadSyncMeta(), cur.settings.deviceId, cur.dailyStats)
            val localSnap = SyncSnapshot(
                version = 1,
                updatedAt = System.currentTimeMillis(),
                deviceId = cur.settings.deviceId,
                settingsUpdatedAt = cur.settings.settingsUpdatedAt,
                playlists = cur.playlists,
                favorites = cur.favorites,
                follows = store.loadFollows(),
                plays = cur.plays,
                dailyStats = cur.dailyStats,
                deviceDaily = meta.deviceDaily,
                statsResetAt = cur.settings.statsResetAt,
                history = cur.history,
                online = cur.onlineTracks,
            )

            cloudSync.syncWithGithubGist(token, cur.settings.syncGithubGistId, localSnap)
                .onSuccess { outcome ->
                    val merged = outcome.merged
                    store.savePlaylists(merged.playlists)
                    store.saveFavorites(merged.favorites)
                    store.saveOnlineTracks(merged.online)
                    store.savePlays(merged.plays)
                    store.saveDailyStats(merged.dailyStats)
                    store.saveHistory(merged.history)
                    store.saveFollows(merged.follows)
                    val newMeta = meta.copy(
                        lastSyncAt = System.currentTimeMillis(),
                        lastSummary = outcome.summary,
                        deviceDaily = merged.deviceDaily,
                        lastDailyTotals = merged.dailyStats,
                        statsResetAt = merged.statsResetAt,
                    )
                    store.saveSyncMeta(newMeta)
                    val newSettings = cur.settings.copy(
                        syncGithubEnabled = true,
                        syncGithubGistId = outcome.gistId,
                        syncLastAt = newMeta.lastSyncAt,
                        statsResetAt = merged.statsResetAt,
                    )
                    store.saveSettings(newSettings)
                    _ui.update {
                        it.copy(
                            syncing = false,
                            syncStatus = outcome.summary,
                            settings = newSettings,
                            playlists = merged.playlists,
                            favorites = merged.favorites,
                            onlineTracks = merged.online,
                            plays = merged.plays,
                            dailyStats = merged.dailyStats,
                            history = merged.history,
                        )
                    }
                    showToast(outcome.summary)
                }
                .onFailure { err ->
                    val msg = err.localizedMessage ?: "Cloud sync failed"
                    _ui.update { it.copy(syncing = false, syncStatus = "Sync error: $msg") }
                    showToast("Sync error: $msg")
                }
        }
    }
}
