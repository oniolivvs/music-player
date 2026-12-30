package com.oniolivvs.musicplayer.ui

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.oniolivvs.musicplayer.BuildConfig
import com.oniolivvs.musicplayer.MusicPlayerApp
import com.oniolivvs.musicplayer.data.CloudSyncManager
import com.oniolivvs.musicplayer.data.GoogleDriveSyncClient
import com.oniolivvs.musicplayer.data.SmartDuplicateDetector
import com.oniolivvs.musicplayer.data.SpotifyImporter
import com.oniolivvs.musicplayer.model.AltPickerState
import com.oniolivvs.musicplayer.model.AndroidReleaseInfo
import com.oniolivvs.musicplayer.model.AppSettings
import com.oniolivvs.musicplayer.model.AppTab
import com.oniolivvs.musicplayer.model.ArtistSpotlight
import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.DayPartCounts
import com.oniolivvs.musicplayer.model.DownloadProgress
import com.oniolivvs.musicplayer.model.DuplicateGroup
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.FollowEntry
import com.oniolivvs.musicplayer.model.HistoryEntry
import com.oniolivvs.musicplayer.model.ImportProgressState
import com.oniolivvs.musicplayer.model.ImportUrlKind
import com.oniolivvs.musicplayer.model.LocalSnapshotInfo
import com.oniolivvs.musicplayer.model.LyricsState
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.PlaybackSaved
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.PlaylistImportResult
import com.oniolivvs.musicplayer.model.SmartDupGroup
import com.oniolivvs.musicplayer.model.SmartTrackInput
import com.oniolivvs.musicplayer.model.RepeatMode
import com.oniolivvs.musicplayer.model.SearchBundle
import com.oniolivvs.musicplayer.model.SleepTimerMode
import com.oniolivvs.musicplayer.model.SortMode
import com.oniolivvs.musicplayer.model.StatLeaderboardRow
import com.oniolivvs.musicplayer.model.StatsSummary
import com.oniolivvs.musicplayer.model.StoreFileHealth
import com.oniolivvs.musicplayer.model.SyncSnapshot
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.YouTubeFeedSection
import com.oniolivvs.musicplayer.model.classifyImportUrl
import com.oniolivvs.musicplayer.model.formatBytes
import com.oniolivvs.musicplayer.model.hourOfTimestamp
import com.oniolivvs.musicplayer.model.normKey
import com.oniolivvs.musicplayer.model.todayDayKey
import com.oniolivvs.musicplayer.player.PlayerController
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.theme.MusicPalette
import com.oniolivvs.musicplayer.ui.theme.defaultPaletteForAccent
import com.oniolivvs.musicplayer.ui.theme.extractArtworkPalette
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.security.MessageDigest
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.UUID

data class PlaylistDupPromptState(
    val playlistId: String,
    val playlistName: String,
    val candidateTrack: Track,
    val existingTitle: String,
    val existingArtist: String,
    val matchKind: com.oniolivvs.musicplayer.model.SmartMatchKind,
    val confidence: Int,
    val reason: String,
)

data class MainUiState(
    val activeTab: AppTab = AppTab.LIBRARY,
    val settings: AppSettings = AppSettings(),
    val palette: MusicPalette = MusicPalette(),
    val localTracks: List<Track> = emptyList(),
    val onlineTracks: Map<String, Track> = emptyMap(),
    val libraryQuery: String = "",
    val sortMode: SortMode = SortMode.DEFAULT,
    val favoritesOnly: Boolean = false,
    val recentOnly: Boolean = false,
    val scanningLibrary: Boolean = false,
    val playlists: List<Playlist> = emptyList(),
    val follows: List<FollowEntry> = emptyList(),
    val blocked: List<String> = emptyList(),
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
    val ytFeedSections: List<YouTubeFeedSection> = emptyList(),
    val ytFeedLoading: Boolean = false,
    val ytSearchHistory: List<String> = emptyList(),
    val playlistPreview: PlaylistImportResult? = null,
    val playlistPreviewLoading: Boolean = false,
    val importModalOpen: Boolean = false,
    val importProgress: ImportProgressState = ImportProgressState(),
    val altPicker: AltPickerState? = null,
    val duplicatesOpen: Boolean = false,
    val duplicatesTab: Int = 0, // 0 = Exact SHA-256, 1 = Advanced Same Song
    val duplicatesLoading: Boolean = false,
    val duplicateGroups: List<DuplicateGroup> = emptyList(),
    val smartDupLoading: Boolean = false,
    val smartDupScanned: Boolean = false,
    val smartDupProgressPhase: String = "",
    val smartDupProgressDone: Int = 0,
    val smartDupProgressTotal: Int = 1,
    val smartDupGroups: List<SmartDupGroup> = emptyList(),
    val smartDupScopePlaylistId: String? = null,
    val smartDupIncludeAudioFp: Boolean = true,
    val smartDupDeleteLocalFiles: Boolean = true,
    val mergePlaylistsOpen: Boolean = false,
    val playlistDupPrompt: PlaylistDupPromptState? = null,
    val localSnapshots: List<LocalSnapshotInfo> = emptyList(),
    val storeHealth: List<StoreFileHealth> = emptyList(),
    val downloadsBytes: Long = 0L,
    val downloadsCount: Int = 0,
    val downloads: Map<String, DownloadProgress> = emptyMap(),
    val hasGithubToken: Boolean = false,
    val hasSpotifyCreds: Boolean = false,
    val gdriveConnected: Boolean = false,
    val gdriveEmail: String = "",
    val gdriveSessionExpired: Boolean = false,
    val gdriveHasSecret: Boolean = false,
    val gdriveWaiting: Boolean = false,
    val gdriveError: String? = null,
    val syncing: Boolean = false,
    val syncStatus: String = "",
    val followChecking: Boolean = false,
    val updateChecking: Boolean = false,
    val updateInfo: AndroidReleaseInfo? = null,
    val nowPlayingOpen: Boolean = false,
    val toastMessage: String? = null,
) {
    private val blockedKeys: Set<String>
        get() = blocked.mapTo(HashSet()) { normKey(it) }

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
            val bk = blockedKeys
            return if (settings.showBlocked || bk.isEmpty()) {
                merged.values.toList()
            } else {
                merged.values.filterNot { normKey(it.path) in bk }
            }
        }

    val trackIndex: Map<String, Track>
        get() {
            val merged = LinkedHashMap<String, Track>()
            for (t in localTracks) merged[normKey(t.path)] = t
            for ((_, t) in onlineTracks) {
                val k = normKey(t.path)
                if (k !in merged) merged[k] = t
            }
            return merged
        }

    val filteredLibrary: List<Track>
        get() {
            val idx = trackIndex
            val source = if (recentOnly) {
                history.mapNotNull { idx[normKey(it.path)] }.distinctBy { normKey(it.path) }
            } else {
                allTracks
            }
            val base = source.filter { tr ->
                val matchesFav = !favoritesOnly || favorites.isFavorite(tr.path)
                val q = libraryQuery.trim().lowercase()
                val matchesQ = q.isEmpty() ||
                    tr.displayTitle.lowercase().contains(q) ||
                    tr.displayArtist.lowercase().contains(q) ||
                    tr.displayAlbum.lowercase().contains(q)
                matchesFav && matchesQ
            }
            if (recentOnly) return base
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
            if (!settings.recoEnabled) return emptyList()
            val idx = trackIndex
            val bk = blockedKeys
            val favs = favorites.global.mapNotNull { idx[normKey(it)] }
            val topPlayed = plays.entries
                .sortedByDescending { it.value.count }
                .mapNotNull { idx[normKey(it.key)] }
            val recent = history.mapNotNull { idx[normKey(it.path)] }
            return (favs + topPlayed + recent + allTracks)
                .filterNot { !settings.showBlocked && normKey(it.path) in bk }
                .distinctBy { normKey(it.path) }
                .take(10)
        }

    fun isBlocked(path: String): Boolean = normKey(path) in blockedKeys

    fun isPlaylistFollowed(playlistId: String, sourceUrl: String?): Boolean =
        follows.any {
            (it.playlistId.isNotBlank() && it.playlistId == playlistId) ||
                (!sourceUrl.isNullOrBlank() && it.url == sourceUrl)
        }

    /** Computes full Windows-parity listening stats summary (4 KPIs, spotlights, 14d trend, streak, dayparts, leaderboards). */
    fun computeStatsSummary(): StatsSummary {
        val idx = trackIndex
        val totalPlays = plays.values.sumOf { it.count }
        val totalSecs = plays.values.sumOf { it.secs }
        val playedKeys = plays.filterValues { it.count > 0 }.keys
        val distinctTracks = playedKeys.size

        val artistAgg = LinkedHashMap<String, Triple<Long, Double, MutableSet<String>>>()
        val albumAgg = LinkedHashMap<String, Pair<Long, Double>>()
        val trackRows = mutableListOf<StatLeaderboardRow>()

        for ((path, stat) in plays) {
            if (stat.count <= 0L) continue
            val tr = idx[normKey(path)]
            val title = tr?.displayTitle ?: path.substringAfterLast('/')
            val artist = tr?.displayArtist ?: "Unknown Artist"
            val album = tr?.displayAlbum?.takeUnless { it == "—" }.orEmpty()
            trackRows.add(
                StatLeaderboardRow(
                    key = path,
                    label = title,
                    sub = artist,
                    plays = stat.count,
                    secs = stat.secs,
                    artworkUri = tr?.artworkUri,
                )
            )
            val prevA = artistAgg[artist]
            if (prevA == null) {
                artistAgg[artist] = Triple(stat.count, stat.secs, mutableSetOf(normKey(path)))
            } else {
                prevA.third.add(normKey(path))
                artistAgg[artist] = Triple(prevA.first + stat.count, prevA.second + stat.secs, prevA.third)
            }
            if (album.isNotBlank()) {
                val prevAl = albumAgg[album] ?: (0L to 0.0)
                albumAgg[album] = (prevAl.first + stat.count) to (prevAl.second + stat.secs)
            }
        }

        val topTracks = trackRows.sortedWith(compareByDescending<StatLeaderboardRow> { it.plays }.thenByDescending { it.secs })
        val leastTracks = trackRows.sortedWith(compareBy<StatLeaderboardRow> { it.plays }.thenBy { it.secs }).take(8)
        val topArtists = artistAgg.entries
            .sortedByDescending { it.value.first }
            .map { (name, agg) ->
                StatLeaderboardRow(
                    key = name,
                    label = name,
                    sub = "${agg.third.size} track${if (agg.third.size == 1) "" else "s"}",
                    plays = agg.first,
                    secs = agg.second,
                )
            }
        val topAlbums = albumAgg.entries
            .sortedByDescending { it.value.first }
            .take(8)
            .map { (name, agg) ->
                StatLeaderboardRow(key = name, label = name, sub = "", plays = agg.first, secs = agg.second)
            }
        val topPlaylists = playlists.mapNotNull { pl ->
            var plPlays = 0L
            var plSecs = 0.0
            for (p in pl.paths) {
                val st = plays[p] ?: plays.entries.firstOrNull { normKey(it.key) == normKey(p) }?.value
                if (st != null) {
                    plPlays += st.count
                    plSecs += st.secs
                }
            }
            if (plPlays > 0L) {
                StatLeaderboardRow(
                    key = pl.id,
                    label = pl.name,
                    sub = "${pl.paths.size} tracks",
                    plays = plPlays,
                    secs = plSecs,
                )
            } else null
        }.sortedByDescending { it.plays }.take(8)

        val today = LocalDate.now(ZoneOffset.UTC)
        val trend14d = (13 downTo 0).map { offset ->
            val key = today.minusDays(offset.toLong()).format(DateTimeFormatter.ISO_LOCAL_DATE)
            key to (dailyStats[key] ?: DailyListeningStat())
        }
        val last7 = trend14d.takeLast(7)
        val playsLast7d = last7.sumOf { it.second.plays }
        val secsLast7d = last7.sumOf { it.second.secs }

        val activeDays = dailyStats.values.count { it.plays > 0L || it.secs >= 10.0 }
        var streak = 0
        var cursor = today
        if ((dailyStats[cursor.format(DateTimeFormatter.ISO_LOCAL_DATE)]?.plays ?: 0L) == 0L) {
            cursor = cursor.minusDays(1)
        }
        while (true) {
            val dKey = cursor.format(DateTimeFormatter.ISO_LOCAL_DATE)
            val ds = dailyStats[dKey]
            if (ds != null && (ds.plays > 0L || ds.secs >= 10.0)) {
                streak++
                cursor = cursor.minusDays(1)
            } else break
        }
        val peakEntry = dailyStats.entries.maxByOrNull { it.value.plays }
        val libCount = allTracks.size
        val libKeys = allTracks.mapTo(HashSet()) { normKey(it.path) }
        val playedInLib = playedKeys.count { normKey(it) in libKeys }
        val coverage = if (libCount > 0) ((playedInLib * 100.0) / libCount).toInt().coerceIn(0, 100) else 0

        var morning = 0
        var afternoon = 0
        var evening = 0
        var night = 0
        for (h in history) {
            when (hourOfTimestamp(h.at)) {
                in 6..11 -> morning++
                in 12..17 -> afternoon++
                in 18..23 -> evening++
                else -> night++
            }
        }

        val topArtRow = topArtists.firstOrNull()
        val topArtistSpotlight = topArtRow?.let { row ->
            val distinctForArt = artistAgg[row.label]?.third?.size ?: 0
            val share = if (totalPlays > 0L) ((row.plays * 100.0) / totalPlays).toInt().coerceIn(1, 100) else 0
            ArtistSpotlight(row.label, row.plays, row.secs, distinctForArt, share)
        }

        return StatsSummary(
            totalPlays = totalPlays,
            totalSecs = totalSecs,
            distinctTracks = distinctTracks,
            distinctArtists = artistAgg.size,
            favoritesCount = favorites.global.size,
            libraryCount = libCount,
            playedInLibraryCount = playedInLib,
            coveragePct = coverage,
            playsLast7d = playsLast7d,
            secsLast7d = secsLast7d,
            avgMinsPerPlay = if (totalPlays > 0) (totalSecs / 60.0) / totalPlays else 0.0,
            avgMinsPerActiveDay = if (activeDays > 0) (totalSecs / 60.0) / activeDays else 0.0,
            activeDaysCount = activeDays,
            currentStreakDays = streak,
            peakDayLabel = peakEntry?.key?.takeLast(5).orEmpty(),
            peakDayPlays = peakEntry?.value?.plays ?: 0L,
            topTrack = topTracks.firstOrNull(),
            topArtist = topArtistSpotlight,
            topTracks = topTracks.take(10),
            topArtists = topArtists.take(10),
            topPlaylists = topPlaylists,
            topAlbums = topAlbums,
            leastTracks = leastTracks,
            trend14d = trend14d,
            dayParts = DayPartCounts(morning, afternoon, evening, night),
        )
    }
}

class MusicViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as MusicPlayerApp
    private val store = app.store
    private val scanner = app.scanner
    private val yt = app.youTubeClient
    private val spotifyImporter = app.spotifyImporter
    private val lyricsRepo = app.lyricsRepository
    private val cloudSync = app.cloudSyncManager
    private val gdriveSync = app.googleDriveSyncClient
    private var autoSyncJob: Job? = null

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
    private var restoredPlaybackOnce = false

    init {
        playerController.connect()
        loadInitialState()
        startListeningStatsLoop()
    }

    override fun onCleared() {
        persistPlaybackSnapshotNow()
        playerController.release()
        super.onCleared()
    }

    private fun loadInitialState() {
        viewModelScope.launch(Dispatchers.IO) {
            val settings = store.loadSettings()
            val playlists = store.loadPlaylists()
            val follows = store.loadFollows()
            val blocked = store.loadBlocked()
            val online = store.loadOnlineTracks()
            val favs = store.loadFavorites()
            val plays = store.loadPlays()
            val daily = store.loadDailyStats()
            val history = store.loadHistory()
            val searchHist = store.loadSearchHistory()
            val hasToken = store.hasGithubToken()
            val hasSpotify = store.hasSpotifyCredentials()
            val gdTokens = store.loadGdriveTokens()
            val gdHasSecret = store.hasGdriveClientSecret() || GoogleDriveSyncClient.builtinClientSecret().isNotEmpty()
            val syncMeta = store.loadSyncMeta()
            val snapshots = store.listLocalSnapshots()
            val health = store.inspectStoreHealth()
            val (dlCount, dlBytes) = computeDownloadsUsage()

            _ui.update {
                it.copy(
                    settings = settings,
                    palette = defaultPaletteForAccent(settings.accent, settings.theme),
                    playlists = playlists,
                    follows = follows,
                    blocked = blocked,
                    onlineTracks = online,
                    favorites = favs,
                    plays = plays,
                    dailyStats = daily,
                    history = history,
                    ytSearchHistory = searchHist,
                    hasGithubToken = hasToken,
                    hasSpotifyCreds = hasSpotify,
                    gdriveConnected = gdTokens != null,
                    gdriveEmail = gdTokens?.email.orEmpty(),
                    gdriveHasSecret = gdHasSecret,
                    syncStatus = syncMeta.lastSummary,
                    localSnapshots = snapshots,
                    storeHealth = health,
                    downloadsCount = dlCount,
                    downloadsBytes = dlBytes,
                )
            }

            val repMode = when (settings.repeatDefault) {
                "all" -> RepeatMode.ALL
                "one" -> RepeatMode.ONE
                else -> RepeatMode.OFF
            }
            withContext(Dispatchers.Main) {
                playerController.applyDefaultPlaybackSettings(
                    shuffle = settings.shuffleDefault,
                    repeatMode = repMode,
                    speed = settings.playbackSpeed,
                )
            }

            rescanLocalLibrary(silent = true)

            if (settings.resumePlayback && !restoredPlaybackOnce) {
                restoredPlaybackOnce = true
                restoreSavedPlayback()
            }

            // Quietly check followed playlists if any haven't been checked in 6h
            if (follows.any { System.currentTimeMillis() - it.lastCheck > 6L * 3600_000L }) {
                checkFollowedPlaylistsNow(silent = true)
            }

            // Quietly auto-sync cloud config, playlists, favorites & stats on startup
            val canAutoSync = settings.syncAuto && (
                (settings.syncGdriveEnabled && gdTokens != null) ||
                    (settings.syncGithubEnabled && hasToken)
                )
            if (canAutoSync) {
                syncNow(silent = true)
            }
        }
    }

    private fun restoreSavedPlayback() {
        val saved = store.loadPlaybackSaved()
        if (saved.queuePaths.isEmpty()) return
        val idx = _ui.value.trackIndex
        val tracks = saved.queuePaths.mapNotNull { path ->
            idx[normKey(path)] ?: if (path.startsWith("yt:")) {
                Track(path = path, title = path.removePrefix("yt:"))
            } else null
        }
        if (tracks.isEmpty()) return
        viewModelScope.launch(Dispatchers.Main) {
            playerController.restoreQueue(tracks, saved.currentIndex, saved.positionMs)
        }
    }

    private fun computeDownloadsUsage(): Pair<Int, Long> {
        val files = scanner.downloadsDir.listFiles { f ->
            f.isFile && !f.name.endsWith(".part")
        }.orEmpty()
        return files.size to files.sumOf { it.length() }
    }

    fun rescanLocalLibrary(silent: Boolean = false) {
        viewModelScope.launch {
            _ui.update { it.copy(scanningLibrary = true) }
            val scanned = scanner.scanAll()
            val (dlCount, dlBytes) = withContext(Dispatchers.IO) { computeDownloadsUsage() }
            _ui.update {
                it.copy(
                    localTracks = scanned,
                    scanningLibrary = false,
                    downloadsCount = dlCount,
                    downloadsBytes = dlBytes,
                )
            }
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
                        persistPlaybackSnapshotNow()
                    }
                }
            }
        }
    }

    private fun persistPlaybackSnapshotNow() {
        if (!_ui.value.settings.resumePlayback) return
        val ps = playerState.value
        if (ps.queue.isEmpty() || ps.currentIndex !in ps.queue.indices) return
        val snap = PlaybackSaved(
            queuePaths = ps.queue.map { it.path }.take(200),
            currentIndex = ps.currentIndex,
            positionMs = ps.positionMs,
            savedAt = System.currentTimeMillis(),
        )
        viewModelScope.launch(Dispatchers.IO) {
            store.savePlaybackSaved(snap)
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

        val entry = HistoryEntry(path = track.path, at = System.currentTimeMillis())
        _ui.update { cur ->
            val updatedHist = (listOf(entry) + cur.history.filterNot { it.path == track.path }).take(200)
            cur.copy(history = updatedHist)
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.saveHistory(_ui.value.history)
        }
        persistPlaybackSnapshotNow()

        refreshDynamicPalette(track.artworkUri)

        if (_ui.value.settings.autoLyrics) {
            loadLyrics(track, forceRefresh = false)
        }
    }

    private fun refreshDynamicPalette(artworkUri: String?) {
        val settings = _ui.value.settings
        if (!settings.artworkTheme) {
            lastPaletteArtUri = null
            _ui.update { it.copy(palette = defaultPaletteForAccent(settings.accent, settings.theme)) }
            return
        }
        if (artworkUri == lastPaletteArtUri && artworkUri != null) return
        lastPaletteArtUri = artworkUri
        viewModelScope.launch {
            val extracted = extractArtworkPalette(app, artworkUri, settings.accent, settings.theme)
            _ui.update { it.copy(palette = extracted) }
        }
    }

    // ─── Navigation & UI controls ────────────────────────────────────────────

    fun selectTab(tab: AppTab) {
        _ui.update { it.copy(activeTab = tab) }
        if (tab == AppTab.YOUTUBE && _ui.value.ytFeedSections.isEmpty() && !_ui.value.ytFeedLoading) {
            reloadYouTubeFeed()
        }
        if (tab == AppTab.MORE) {
            refreshBackupAndStorageInfo()
        }
    }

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
    fun toggleFavoritesFilter() = _ui.update { it.copy(favoritesOnly = !it.favoritesOnly, recentOnly = false) }
    fun toggleRecentFilter() = _ui.update { it.copy(recentOnly = !it.recentOnly, favoritesOnly = false) }
    fun openPlaylist(playlistId: String?) = _ui.update { it.copy(selectedPlaylistId = playlistId) }

    fun filterLibraryByArtist(artist: String) {
        _ui.update {
            it.copy(
                activeTab = AppTab.LIBRARY,
                libraryQuery = artist,
                favoritesOnly = false,
                recentOnly = false,
            )
        }
    }

    fun showToast(msg: String) {
        _ui.update { it.copy(toastMessage = msg) }
        viewModelScope.launch {
            delay(3000L)
            _ui.update { if (it.toastMessage == msg) it.copy(toastMessage = null) else it }
        }
    }

    // ─── Playback actions ────────────────────────────────────────────────────

    fun playList(tracks: List<Track>, startIndex: Int = 0, shuffle: Boolean = false) {
        if (tracks.isEmpty()) return
        val newOnline = tracks.filter { it.path.startsWith("yt:") }
        if (newOnline.isNotEmpty()) rememberOnlineTracks(newOnline)
        playerController.playTracks(tracks, startIndex, shuffle)
    }

    fun playSingleTrack(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        if (_ui.value.settings.continueWithLibrary && _ui.value.allTracks.size > 1) {
            val lib = _ui.value.allTracks
            val idx = lib.indexOfFirst { normKey(it.path) == normKey(track.path) }
            if (idx >= 0) {
                playerController.playTracks(lib, idx, shuffle = false)
                return
            }
        }
        playerController.playTracks(listOf(track), 0, shuffle = false)
    }

    fun playTrackByPath(path: String) {
        val tr = _ui.value.trackIndex[normKey(path)]
            ?: if (path.startsWith("yt:")) Track(path = path, title = path.removePrefix("yt:")) else return
        playSingleTrack(tr)
    }

    fun playNext(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        playerController.playNext(track)
        showToast("Playing next: ${track.displayTitle}")
    }

    fun addToQueue(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        playerController.addToQueue(track)
        showToast("Added to queue: ${track.displayTitle}")
    }

    fun setPlaybackSpeed(speed: Float) {
        playerController.setPlaybackSpeed(speed)
        updateSettings { it.copy(playbackSpeed = speed.coerceIn(0.5f, 2.0f)) }
    }

    fun setSleepTimer(mode: SleepTimerMode) {
        playerController.setSleepTimer(mode)
        showToast(if (mode == SleepTimerMode.OFF) "Sleep timer off" else "Sleep timer: ${mode.label}")
    }

    private fun rememberOnlineTracks(tracks: List<Track>) {
        _ui.update { cur ->
            val next = cur.onlineTracks.toMutableMap()
            for (t in tracks) {
                if (t.path.startsWith("yt:")) next[t.path] = t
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

    // ─── Favorites, Blocklist & Playlists ────────────────────────────────────

    fun toggleFavorite(track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        val updated = _ui.value.favorites.toggleGlobal(track.path)
        _ui.update { it.copy(favorites = updated) }
        viewModelScope.launch(Dispatchers.IO) { store.saveFavorites(updated) }
    }

    fun togglePlaylistFavorite(playlistId: String, track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        val updated = _ui.value.favorites.toggleInPlaylist(playlistId, track.path)
        _ui.update { it.copy(favorites = updated) }
        viewModelScope.launch(Dispatchers.IO) { store.saveFavorites(updated) }
    }

    fun blockTrack(track: Track) {
        val k = normKey(track.path)
        if (_ui.value.blocked.any { normKey(it) == k }) return
        val next = _ui.value.blocked + track.path
        _ui.update { it.copy(blocked = next) }
        viewModelScope.launch(Dispatchers.IO) { store.saveBlocked(next) }
        showToast("Hidden: ${track.displayTitle}")
    }

    fun unblockTrack(path: String) {
        val k = normKey(path)
        val next = _ui.value.blocked.filterNot { normKey(it) == k }
        _ui.update { it.copy(blocked = next) }
        viewModelScope.launch(Dispatchers.IO) { store.saveBlocked(next) }
        showToast("Track unblocked")
    }

    fun createPlaylist(
        name: String,
        initialTracks: List<Track> = emptyList(),
        sourceUrl: String? = null,
    ): Playlist? {
        val clean = name.trim()
        if (clean.isEmpty()) return null
        if (initialTracks.isNotEmpty()) rememberOnlineTracks(initialTracks)
        val pl = Playlist(
            id = "pl-" + UUID.randomUUID().toString().replace("-", "").take(10),
            name = clean,
            paths = initialTracks.map { it.path }.distinctBy { normKey(it) },
            sourceUrl = sourceUrl,
        )
        val next = listOf(pl) + _ui.value.playlists
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
        showToast("Created playlist \"$clean\" (${pl.paths.size} tracks)")
        return pl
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
        val nextFollows = _ui.value.follows.filterNot { it.playlistId == playlistId }
        _ui.update {
            it.copy(
                playlists = next,
                follows = nextFollows,
                selectedPlaylistId = if (it.selectedPlaylistId == playlistId) null else it.selectedPlaylistId,
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.savePlaylists(next)
            store.saveFollows(nextFollows)
        }
        showToast("Playlist deleted")
    }

    private fun buildSmartInput(tr: Track, cur: MainUiState, playlists: List<String> = emptyList()): SmartTrackInput {
        val isOnline = tr.isOnline
        val diskPath = tr.localFile.ifBlank { tr.path }
        val file = if (isOnline) null else File(diskPath)
        val bytes = if (file != null && file.isFile) file.length() else 0L
        val ext = if (isOnline) "yt" else diskPath.substringAfterLast('.', "audio").lowercase()
        val plays = cur.plays[tr.path]?.count ?: 0L
        val isFav = cur.favorites.isFavorite(tr.path)
        return SmartTrackInput(
            path = tr.path,
            localFilePath = if (isOnline) "" else diskPath,
            title = tr.displayTitle,
            artist = tr.displayArtist,
            durationSecs = tr.durationSecs,
            isOnline = isOnline,
            fileBytes = bytes,
            ext = ext,
            ytId = com.oniolivvs.musicplayer.model.ytIdForPath(tr.path),
            playlists = playlists,
            playCount = plays,
            isFavorite = isFav,
        )
    }

    fun setPlaylistDedupOnAdd(enabled: Boolean) {
        updateSettings { it.copy(playlistDedupOnAdd = enabled) }
    }

    fun openMergePlaylists() {
        _ui.update { it.copy(mergePlaylistsOpen = true) }
    }

    fun dismissMergePlaylists() {
        _ui.update { it.copy(mergePlaylistsOpen = false) }
    }

    fun executeMergePlaylists(
        name: String,
        selectedIds: Set<String>,
        smartDedup: Boolean,
        autoRemoveSourceDups: Boolean,
    ) {
        val cleanName = name.trim()
        if (cleanName.isEmpty()) {
            showToast("Enter a playlist name")
            return
        }
        if (selectedIds.isEmpty()) {
            showToast("Select at least one playlist")
            return
        }
        _ui.update { it.copy(mergePlaylistsOpen = false) }
        val cur = _ui.value
        viewModelScope.launch(Dispatchers.IO) {
            val idx = cur.trackIndex
            val mergedPaths = mutableListOf<String>()
            val acceptedInputs = mutableListOf<SmartTrackInput>()
            val seenExact = HashSet<String>()
            var skippedDups = 0
            val sourceDupsToRemove = mutableListOf<Pair<String, String>>()

            for (pl in cur.playlists) {
                if (pl.id !in selectedIds) continue
                for (p in pl.paths) {
                    val nk = normKey(p)
                    if (nk in seenExact) {
                        skippedDups++
                        continue
                    }
                    if (smartDedup) {
                        val tr = idx[nk]
                        if (tr != null) {
                            val cand = buildSmartInput(tr, cur)
                            if (SmartDuplicateDetector.findPlaylistDuplicate(cand, acceptedInputs) != null) {
                                skippedDups++
                                if (autoRemoveSourceDups) sourceDupsToRemove.add(pl.id to nk)
                                continue
                            }
                            acceptedInputs.add(cand)
                        }
                    }
                    seenExact.add(nk)
                    mergedPaths.add(p)
                }
            }

            var removedFromSources = 0
            val updatedBase = if (autoRemoveSourceDups && sourceDupsToRemove.isNotEmpty()) {
                val remByPl = sourceDupsToRemove.groupBy({ it.first }, { it.second }).mapValues { it.value.toHashSet() }
                cur.playlists.map { pl ->
                    val rem = remByPl[pl.id]
                    if (rem == null) pl
                    else {
                        val filtered = pl.paths.filter { normKey(it) !in rem }
                        removedFromSources += (pl.paths.size - filtered.size).coerceAtLeast(0)
                        pl.copy(paths = filtered)
                    }
                }
            } else cur.playlists

            val newPl = Playlist(
                id = UUID.randomUUID().toString(),
                name = cleanName,
                paths = mergedPaths,
            )
            val next = updatedBase + newPl
            store.savePlaylists(next)
            _ui.update { it.copy(playlists = next, selectedPlaylistId = newPl.id) }
            val msg = when {
                removedFromSources > 0 -> "Created \"$cleanName\" (${mergedPaths.size} tracks · $skippedDups skipped · $removedFromSources cleaned)"
                skippedDups > 0 -> "Created \"$cleanName\" (${mergedPaths.size} tracks · $skippedDups duplicates skipped)"
                else -> "Created \"$cleanName\" (${mergedPaths.size} tracks)"
            }
            showToast(msg)
        }
    }

    fun addTrackToPlaylist(playlistId: String, track: Track) {
        val cur = _ui.value
        val pl = cur.playlists.firstOrNull { it.id == playlistId } ?: return
        val targetKey = normKey(track.path)
        if (pl.paths.any { normKey(it) == targetKey }) {
            showToast("Already in \"${pl.name}\"")
            return
        }
        if (cur.settings.playlistDedupOnAdd) {
            val idx = cur.trackIndex
            val candInput = buildSmartInput(track, cur)
            val existingInputs = pl.paths.mapNotNull { idx[normKey(it)] }.map { buildSmartInput(it, cur) }
            val hit = SmartDuplicateDetector.findPlaylistDuplicate(candInput, existingInputs)
            if (hit != null) {
                _ui.update {
                    it.copy(
                        playlistDupPrompt = PlaylistDupPromptState(
                            playlistId = playlistId,
                            playlistName = pl.name,
                            candidateTrack = track,
                            existingTitle = hit.existingTitle,
                            existingArtist = hit.existingArtist,
                            matchKind = hit.matchKind,
                            confidence = hit.confidence,
                            reason = hit.reason,
                        )
                    )
                }
                return
            }
        }
        addTrackToPlaylistForce(playlistId, track)
    }

    fun addTrackToPlaylistForce(playlistId: String, track: Track) {
        if (track.path.startsWith("yt:")) rememberOnlineTracks(listOf(track))
        val targetKey = normKey(track.path)
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId) pl
            else if (pl.paths.any { normKey(it) == targetKey }) pl
            else pl.copy(paths = pl.paths + track.path)
        }
        _ui.update { it.copy(playlists = next, playlistDupPrompt = null) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
        val plName = next.firstOrNull { it.id == playlistId }?.name.orEmpty()
        showToast("Added to \"$plName\"")
    }

    fun dismissPlaylistDupPrompt() {
        _ui.update { it.copy(playlistDupPrompt = null) }
    }

    fun confirmPlaylistDupDelete() {
        val prompt = _ui.value.playlistDupPrompt ?: return
        _ui.update { it.copy(playlistDupPrompt = null) }
        val tr = prompt.candidateTrack
        val nk = normKey(tr.path)
        val cur = _ui.value
        viewModelScope.launch(Dispatchers.IO) {
            val diskPath = tr.localFile.ifBlank { tr.path }
            if (!tr.isOnline && diskPath.isNotBlank()) {
                runCatching { File(diskPath).takeIf { it.isFile }?.delete() }
            }
            val nextLocal = cur.localTracks.filter { normKey(it.path) != nk }
            val nextOnline = cur.onlineTracks.filterKeys { normKey(it) != nk }
            val nextPlaylists = cur.playlists.map { pl -> pl.copy(paths = pl.paths.filter { normKey(it) != nk }) }
            val nextFavs = cur.favorites.copy(global = cur.favorites.global.filter { normKey(it) != nk })
            store.savePlaylists(nextPlaylists)
            store.saveOnlineTracks(nextOnline)
            store.saveFavorites(nextFavs)
            _ui.update {
                it.copy(
                    localTracks = nextLocal,
                    onlineTracks = nextOnline,
                    playlists = nextPlaylists,
                    favorites = nextFavs,
                )
            }
            showToast(if (!tr.isOnline) "Duplicate file deleted" else "Duplicate track removed")
        }
    }

    fun removeTrackFromPlaylist(playlistId: String, index: Int) {
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId || index !in pl.paths.indices) pl
            else pl.copy(paths = pl.paths.toMutableList().apply { removeAt(index) })
        }
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
    }

    fun moveTrackInPlaylist(playlistId: String, from: Int, to: Int) {
        val next = _ui.value.playlists.map { pl ->
            if (pl.id != playlistId || from !in pl.paths.indices || to !in pl.paths.indices || from == to) pl
            else {
                val list = pl.paths.toMutableList()
                val item = list.removeAt(from)
                list.add(to, item)
                pl.copy(paths = list)
            }
        }
        _ui.update { it.copy(playlists = next) }
        viewModelScope.launch(Dispatchers.IO) { store.savePlaylists(next) }
    }

    fun downloadPlaylistOffline(playlistId: String) {
        val pl = _ui.value.playlists.firstOrNull { it.id == playlistId } ?: return
        val idx = _ui.value.trackIndex
        val candidates = pl.paths.mapNotNull { idx[normKey(it)] }
            .filter { it.videoId != null && it.localFile.isBlank() }
        if (candidates.isEmpty()) {
            showToast("All tracks in \"${pl.name}\" are already offline")
            return
        }
        showToast("Downloading ${candidates.size} tracks offline…")
        viewModelScope.launch {
            for ((idxDl, tr) in candidates.withIndex()) {
                if (idxDl > 0) {
                    val cd = yt.governor.remainingCooldownMs()
                    val pace = (450L + (Math.random() * 400).toLong()).coerceAtLeast(cd)
                    kotlinx.coroutines.delay(pace)
                }
                downloadTrackOfflineSync(tr)
            }
            showToast("Finished downloading \"${pl.name}\"")
        }
    }

    // ─── Followed Playlists (Windows parity) ─────────────────────────────────

    fun toggleFollowPlaylist(playlist: Playlist) {
        val url = playlist.sourceUrl?.takeIf { it.isNotBlank() } ?: run {
            showToast("Only YouTube-imported playlists can be followed")
            return
        }
        val already = _ui.value.isPlaylistFollowed(playlist.id, url)
        val next = if (already) {
            _ui.value.follows.filterNot { it.playlistId == playlist.id || it.url == url }
        } else {
            val entry = FollowEntry(
                id = YouTubeClient.extractPlaylistId(url) ?: playlist.id,
                url = url,
                name = playlist.name,
                playlistId = playlist.id,
                autoDownload = _ui.value.settings.autoDownloadFollows,
                lastCheck = System.currentTimeMillis(),
                lastCount = playlist.paths.size,
            )
            listOf(entry) + _ui.value.follows
        }
        _ui.update { it.copy(follows = next) }
        viewModelScope.launch(Dispatchers.IO) { store.saveFollows(next) }
        showToast(if (already) "Unfollowed \"${playlist.name}\"" else "Following \"${playlist.name}\"")
    }

    fun checkFollowedPlaylistsNow(silent: Boolean = false) {
        val follows = _ui.value.follows
        if (follows.isEmpty()) {
            if (!silent) showToast("No followed playlists yet")
            return
        }
        if (_ui.value.followChecking) return
        _ui.update { it.copy(followChecking = true) }
        viewModelScope.launch {
            var totalAdded = 0
            val updatedFollows = mutableListOf<FollowEntry>()
            val toDownload = mutableListOf<Track>()

            for (f in follows) {
                val res = yt.importPlaylist(f.url).getOrNull()
                if (res != null && res.tracks.isNotEmpty()) {
                    rememberOnlineTracks(res.tracks)
                    val targetPl = _ui.value.playlists.firstOrNull {
                        it.id == f.playlistId || it.sourceUrl == f.url || it.name.equals(f.name, ignoreCase = true)
                    }
                    if (targetPl != null) {
                        val existingKeys = targetPl.paths.mapTo(HashSet()) { normKey(it) }
                        val freshTracks = res.tracks.filter { normKey(it.path) !in existingKeys }
                        if (freshTracks.isNotEmpty()) {
                            totalAdded += freshTracks.size
                            val updatedPl = targetPl.copy(paths = targetPl.paths + freshTracks.map { it.path })
                            _ui.update { cur ->
                                cur.copy(playlists = cur.playlists.map { if (it.id == updatedPl.id) updatedPl else it })
                            }
                            if (f.autoDownload) toDownload.addAll(freshTracks)
                        }
                    }
                    updatedFollows.add(f.copy(lastCheck = System.currentTimeMillis(), lastCount = res.tracks.size))
                } else {
                    updatedFollows.add(f)
                }
            }

            _ui.update { it.copy(follows = updatedFollows, followChecking = false) }
            withContext(Dispatchers.IO) {
                store.saveFollows(updatedFollows)
                store.savePlaylists(_ui.value.playlists)
            }
            if (toDownload.isNotEmpty()) {
                for (tr in toDownload) downloadTrackOfflineSync(tr)
            }
            if (!silent || totalAdded > 0) {
                showToast(
                    if (totalAdded > 0) "Followed playlists: +$totalAdded new track(s)"
                    else "Followed playlists are up to date"
                )
            }
        }
    }

    // ─── Universal Import Modal (YouTube + YT Music + Shorts + Spotify + Text) ──

    fun openImportModal() = _ui.update {
        it.copy(importModalOpen = true, importProgress = ImportProgressState())
    }

    fun dismissImportModal() {
        if (_ui.value.importProgress.busy) return
        _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
    }

    fun startUniversalImport(
        rawInput: String,
        customName: String,
        targetPlaylistId: String?,
        saveLocal: Boolean,
        followPlaylist: Boolean,
        autoDownloadFollow: Boolean,
    ) {
        val trimmed = rawInput.trim()
        val kind = classifyImportUrl(trimmed)
        if (kind == ImportUrlKind.UNKNOWN) {
            _ui.update {
                it.copy(importProgress = ImportProgressState(busy = false, status = "Enter a valid YouTube, Spotify URL or Artist - Title list", error = true))
            }
            return
        }

        viewModelScope.launch {
            _ui.update { it.copy(importProgress = ImportProgressState(busy = true, status = "Fetching metadata…", fraction = 0.05f)) }

            when (kind) {
                ImportUrlKind.YOUTUBE_VIDEO -> {
                    val vid = YouTubeClient.extractVideoId(trimmed)
                    if (vid == null) {
                        _ui.update { it.copy(importProgress = ImportProgressState(false, "Could not extract YouTube video ID", error = true)) }
                        return@launch
                    }
                    val info = runCatching {
                        withContext(Dispatchers.IO) { yt.fetchPlayerBlocking(vid, forceRefresh = false) }
                    }.getOrElse { err ->
                        _ui.update { it.copy(importProgress = ImportProgressState(false, err.localizedMessage ?: "Failed to load video", error = true)) }
                        return@launch
                    }
                    val track = Track(
                        path = "yt:$vid",
                        title = info.title,
                        artist = info.artist,
                        durationSecs = info.durationSecs,
                        thumbnail = "https://i.ytimg.com/vi/$vid/hqdefault.jpg",
                    )
                    rememberOnlineTracks(listOf(track))
                    if (!targetPlaylistId.isNullOrBlank()) {
                        addTrackToPlaylist(targetPlaylistId, track)
                    }
                    _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
                    showToast("Imported: ${track.displayTitle}")
                    if (saveLocal) downloadTrackOffline(track)
                }

                ImportUrlKind.YOUTUBE_PLAYLIST -> {
                    val res = yt.importPlaylist(trimmed).getOrElse { err ->
                        _ui.update { it.copy(importProgress = ImportProgressState(false, err.localizedMessage ?: "Could not load YouTube playlist", error = true)) }
                        return@launch
                    }
                    if (res.tracks.isEmpty()) {
                        _ui.update { it.copy(importProgress = ImportProgressState(false, "Playlist is empty or private", error = true)) }
                        return@launch
                    }
                    val plName = customName.trim().ifEmpty { res.title }
                    val pl = createPlaylist(plName, res.tracks, sourceUrl = res.url)
                    if (followPlaylist && pl != null) {
                        val entry = FollowEntry(
                            id = YouTubeClient.extractPlaylistId(res.url) ?: pl.id,
                            url = res.url,
                            name = pl.name,
                            playlistId = pl.id,
                            autoDownload = autoDownloadFollow,
                            lastCheck = System.currentTimeMillis(),
                            lastCount = res.tracks.size,
                        )
                        val nextFollows = listOf(entry) + _ui.value.follows.filterNot { it.url == res.url }
                        _ui.update { it.copy(follows = nextFollows) }
                        withContext(Dispatchers.IO) { store.saveFollows(nextFollows) }
                    }
                    _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
                    if (saveLocal && pl != null) downloadPlaylistOffline(pl.id)
                }

                ImportUrlKind.SPOTIFY -> {
                    val (spId, spSecret) = withContext(Dispatchers.IO) {
                        store.loadSpotifyClientId() to store.loadSpotifyClientSecret()
                    }
                    val spRes = spotifyImporter.importSpotifyUrl(trimmed, spId, spSecret).getOrElse { err ->
                        _ui.update { it.copy(importProgress = ImportProgressState(false, err.localizedMessage ?: "Spotify import failed", error = true)) }
                        return@launch
                    }
                    _ui.update {
                        it.copy(importProgress = ImportProgressState(true, "Matching ${spRes.tracks.size} Spotify tracks on YouTube…", 0.1f))
                    }
                    val resolved = spotifyImporter.resolveTracksOnYouTube(spRes.tracks, yt) { done, total, label ->
                        val frac = if (total > 0) (done.toFloat() / total.toFloat()).coerceIn(0.05f, 1f) else 1f
                        _ui.update {
                            it.copy(importProgress = ImportProgressState(true, "Matching ${done + 1}/$total: $label", frac))
                        }
                    }
                    if (resolved.isEmpty()) {
                        _ui.update { it.copy(importProgress = ImportProgressState(false, "Could not match any Spotify tracks on YouTube", error = true)) }
                        return@launch
                    }
                    if (resolved.size == 1 && trimmed.contains("/track/", ignoreCase = true) && customName.isBlank()) {
                        rememberOnlineTracks(resolved)
                        if (!targetPlaylistId.isNullOrBlank()) addTrackToPlaylist(targetPlaylistId, resolved.first())
                        _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
                        showToast("Imported from Spotify: ${resolved.first().displayTitle}")
                        if (saveLocal) downloadTrackOffline(resolved.first())
                    } else {
                        val plName = customName.trim().ifEmpty { spRes.name }
                        val pl = createPlaylist(plName, resolved, sourceUrl = trimmed)
                        _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
                        showToast("Imported \"$plName\" (${resolved.size}/${spRes.tracks.size} matched)")
                        if (saveLocal && pl != null) downloadPlaylistOffline(pl.id)
                    }
                }

                ImportUrlKind.TEXT_LIST -> {
                    val parsed = SpotifyImporter.parseTextTrackList(trimmed)
                    if (parsed.isEmpty()) {
                        _ui.update { it.copy(importProgress = ImportProgressState(false, "No valid track lines found", error = true)) }
                        return@launch
                    }
                    val resolved = spotifyImporter.resolveTracksOnYouTube(parsed, yt) { done, total, label ->
                        val frac = if (total > 0) (done.toFloat() / total.toFloat()).coerceIn(0.05f, 1f) else 1f
                        _ui.update {
                            it.copy(importProgress = ImportProgressState(true, "Matching ${done + 1}/$total: $label", frac))
                        }
                    }
                    if (resolved.isEmpty()) {
                        _ui.update { it.copy(importProgress = ImportProgressState(false, "Could not match any tracks on YouTube", error = true)) }
                        return@launch
                    }
                    val plName = customName.trim().ifEmpty { "Imported List" }
                    val pl = createPlaylist(plName, resolved)
                    _ui.update { it.copy(importModalOpen = false, importProgress = ImportProgressState()) }
                    if (saveLocal && pl != null) downloadPlaylistOffline(pl.id)
                }

                ImportUrlKind.UNKNOWN -> Unit
            }
        }
    }

    // ─── Alternative Source Picker (Windows parity) ──────────────────────────

    fun openAlternativePicker(track: Track) {
        val q = "${track.artist} ${track.title}".trim().ifEmpty { track.displayTitle }
        _ui.update {
            it.copy(altPicker = AltPickerState(sourcePath = track.path, sourceTitle = track.displayTitle, loading = true))
        }
        viewModelScope.launch {
            yt.search(q)
                .onSuccess { bundle ->
                    val cands = bundle.videos.filterNot { normKey(it.path) == normKey(track.path) }.take(10)
                    _ui.update { cur ->
                        cur.copy(altPicker = cur.altPicker?.copy(loading = false, candidates = cands))
                    }
                }
                .onFailure { err ->
                    _ui.update { cur ->
                        cur.copy(altPicker = cur.altPicker?.copy(loading = false, error = err.localizedMessage ?: "Search failed"))
                    }
                }
        }
    }

    fun dismissAlternativePicker() = _ui.update { it.copy(altPicker = null) }

    fun applyAlternativeSource(oldPath: String, replacement: Track) {
        val oldK = normKey(oldPath)
        rememberOnlineTracks(listOf(replacement))
        val updatedPlaylists = _ui.value.playlists.map { pl ->
            pl.copy(paths = pl.paths.map { if (normKey(it) == oldK) replacement.path else it }.distinctBy { normKey(it) })
        }
        val updatedFavs = _ui.value.favorites.replacePath(oldPath, replacement.path)
        val updatedOnline = _ui.value.onlineTracks.toMutableMap().apply {
            remove(oldPath)
            put(replacement.path, replacement)
        }
        _ui.update {
            it.copy(
                playlists = updatedPlaylists,
                favorites = updatedFavs,
                onlineTracks = updatedOnline,
                altPicker = null,
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.savePlaylists(updatedPlaylists)
            store.saveFavorites(updatedFavs)
            store.saveOnlineTracks(updatedOnline)
        }
        playerController.replaceTrackInQueue(oldPath, replacement, autoPlayIfCurrent = true)
        showToast("Switched source to: ${replacement.displayTitle}")
    }

    // ─── YouTube Feed, Search, Playlist Preview & Offline Downloads ──────────

    fun setYouTubeQuery(q: String) = _ui.update { it.copy(ytQuery = q) }

    fun setYouTubeView(mode: String) {
        updateSettings { it.copy(ytView = if (mode == "grid") "grid" else "list") }
    }

    fun reloadYouTubeFeed() {
        if (_ui.value.ytFeedLoading) return
        _ui.update { it.copy(ytFeedLoading = true) }
        val idx = _ui.value.trackIndex
        val seeds = _ui.value.history.take(5).mapNotNull { h ->
            val tr = idx[normKey(h.path)]
            tr?.artist?.takeIf { it.isNotBlank() && !it.equals("unknown artist", ignoreCase = true) }
        }.distinct().take(2)
        viewModelScope.launch {
            yt.fetchHomeFeed(seeds)
                .onSuccess { sections ->
                    _ui.update { it.copy(ytFeedLoading = false, ytFeedSections = sections) }
                }
                .onFailure {
                    _ui.update { it.copy(ytFeedLoading = false) }
                }
        }
    }

    fun searchYouTube(rawQuery: String = _ui.value.ytQuery) {
        val query = rawQuery.trim()
        if (query.isEmpty()) return

        // Spotify link pasted directly into search bar -> open Import modal seamlessly!
        if (classifyImportUrl(query) == ImportUrlKind.SPOTIFY) {
            startUniversalImport(
                rawInput = query,
                customName = "",
                targetPlaylistId = null,
                saveLocal = _ui.value.settings.autoSaveImports,
                followPlaylist = false,
                autoDownloadFollow = false,
            )
            _ui.update { it.copy(importModalOpen = true) }
            return
        }

        // Direct YouTube playlist URL pasted into search bar -> open playlist import preview!
        if (YouTubeClient.extractPlaylistId(query) != null && query.contains("list=")) {
            previewYouTubePlaylist(query)
            return
        }

        // Direct YouTube / YouTube Music / Shorts video URL pasted -> resolve & play immediately!
        if (query.contains("youtu.be/") || query.contains("youtube.com/watch") || query.contains("youtube.com/shorts/")) {
            val vid = YouTubeClient.extractVideoId(query)
            if (vid != null) {
                viewModelScope.launch {
                    _ui.update { it.copy(ytLoading = true, ytError = null) }
                    val res = runCatching {
                        withContext(Dispatchers.IO) { yt.fetchPlayerBlocking(vid, forceRefresh = false) }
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
                            it.copy(ytLoading = false, ytResults = SearchBundle(videos = listOf(track)))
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
                        it.copy(playlistPreviewLoading = false, ytError = err.localizedMessage ?: "Could not load playlist")
                    }
                }
        }
    }

    fun dismissPlaylistPreview() = _ui.update { it.copy(playlistPreview = null) }

    fun importPreviewedPlaylist(result: PlaylistImportResult) {
        val pl = createPlaylist(result.title, result.tracks, sourceUrl = result.url)
        if (_ui.value.settings.autoFollowImports && pl != null) {
            toggleFollowPlaylist(pl)
        }
        _ui.update { it.copy(playlistPreview = null) }
        if (_ui.value.settings.autoSaveImports && pl != null) {
            downloadPlaylistOffline(pl.id)
        }
    }

    fun downloadTrackOffline(track: Track) {
        viewModelScope.launch { downloadTrackOfflineSync(track) }
    }

    private suspend fun downloadTrackOfflineSync(track: Track) {
        val vid = track.videoId ?: return
        if (_ui.value.downloads[vid]?.done == false && _ui.value.downloads[vid]?.error == null) return
        rememberOnlineTracks(listOf(track))
        _ui.update {
            it.copy(downloads = it.downloads + (vid to DownloadProgress(vid, track.displayTitle, 0f, "Connecting…")))
        }
        yt.downloadAudio(
            track = track,
            destDir = scanner.downloadsDir,
            qualitySetting = _ui.value.settings.downloadQuality,
            onStatus = { statusText ->
                _ui.update { cur ->
                    val existing = cur.downloads[vid] ?: return@update cur
                    cur.copy(downloads = cur.downloads + (vid to existing.copy(status = statusText)))
                }
            },
        ) { frac ->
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
            val (dlCount, dlBytes) = withContext(Dispatchers.IO) { computeDownloadsUsage() }
            _ui.update { cur ->
                val nextLocal = (listOf(offlineTrack) + cur.localTracks.filterNot { normKey(it.path) == normKey(track.path) })
                cur.copy(
                    localTracks = nextLocal,
                    downloadsCount = dlCount,
                    downloadsBytes = dlBytes,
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

    fun deleteOfflineFile(track: Track) {
        if (track.localFile.isBlank()) return
        viewModelScope.launch(Dispatchers.IO) {
            val f = File(track.localFile)
            val deleted = runCatching { f.exists() && f.delete() }.getOrDefault(false)
            val (dlCount, dlBytes) = computeDownloadsUsage()
            _ui.update { cur ->
                cur.copy(
                    localTracks = cur.localTracks.filterNot { it.localFile == track.localFile },
                    downloadsCount = dlCount,
                    downloadsBytes = dlBytes,
                )
            }
            withContext(Dispatchers.Main) {
                showToast(if (deleted) "Deleted offline copy: ${track.displayTitle}" else "Could not delete file")
            }
        }
    }

    // ─── Storage Maintenance & SHA-256 Duplicate Cleaner (Windows parity) ────

    fun cleanPartialDownloads() {
        viewModelScope.launch(Dispatchers.IO) {
            val parts = scanner.downloadsDir.listFiles { f -> f.isFile && f.name.endsWith(".part") }.orEmpty()
            var freed = 0L
            for (p in parts) {
                freed += p.length()
                runCatching { p.delete() }
            }
            val (dlCount, dlBytes) = computeDownloadsUsage()
            _ui.update { it.copy(downloadsCount = dlCount, downloadsBytes = dlBytes) }
            withContext(Dispatchers.Main) {
                showToast(
                    if (parts.isEmpty()) "No partial downloads to clean"
                    else "Cleaned ${parts.size} partial file(s) (${formatBytes(freed)})"
                )
            }
        }
    }

    fun scanDuplicateFiles() {
        _ui.update { it.copy(duplicatesOpen = true, duplicatesTab = 0, duplicatesLoading = true, duplicateGroups = emptyList()) }
        viewModelScope.launch(Dispatchers.IO) {
            val files = scanner.downloadsDir.listFiles { f -> f.isFile && !f.name.endsWith(".part") }.orEmpty()
            val bySize = files.groupBy { it.length() }.filter { it.key > 0L && it.value.size > 1 }
            val groups = mutableListOf<DuplicateGroup>()
            val buf = ByteArray(64 * 1024)
            for ((size, sameSize) in bySize) {
                val byHash = LinkedHashMap<String, MutableList<String>>()
                for (f in sameSize) {
                    val md = MessageDigest.getInstance("SHA-256")
                    runCatching {
                        f.inputStream().use { inp ->
                            while (true) {
                                val n = inp.read(buf)
                                if (n <= 0) break
                                md.update(buf, 0, n)
                            }
                        }
                        val hex = md.digest().joinToString("") { "%02x".format(it) }
                        byHash.getOrPut(hex) { mutableListOf() }.add(f.absolutePath)
                    }
                }
                for ((hash, paths) in byHash) {
                    if (paths.size > 1) {
                        groups.add(DuplicateGroup(hash = hash, bytes = size, paths = paths.sorted(), keepIndex = 0))
                    }
                }
            }
            _ui.update { it.copy(duplicatesLoading = false, duplicateGroups = groups) }
        }
    }

    fun openSmartDuplicates(scopePlaylistId: String? = null) {
        _ui.update {
            it.copy(
                duplicatesOpen = true,
                duplicatesTab = 1,
                smartDupScopePlaylistId = scopePlaylistId,
            )
        }
        scanSmartDuplicates(scopePlaylistId, _ui.value.smartDupIncludeAudioFp)
    }

    fun switchDuplicatesTab(tab: Int) {
        _ui.update { it.copy(duplicatesTab = tab) }
        val cur = _ui.value
        if (tab == 0 && cur.duplicateGroups.isEmpty() && !cur.duplicatesLoading) {
            scanDuplicateFiles()
        } else if (tab == 1 && !cur.smartDupScanned && !cur.smartDupLoading) {
            scanSmartDuplicates(cur.smartDupScopePlaylistId, cur.smartDupIncludeAudioFp)
        }
    }

    fun setSmartDupScope(playlistId: String?) {
        _ui.update { it.copy(smartDupScopePlaylistId = playlistId) }
        scanSmartDuplicates(playlistId, _ui.value.smartDupIncludeAudioFp)
    }

    fun setSmartDupIncludeAudioFp(enabled: Boolean) {
        _ui.update { it.copy(smartDupIncludeAudioFp = enabled) }
        scanSmartDuplicates(_ui.value.smartDupScopePlaylistId, enabled)
    }

    fun setSmartDupDeleteLocalFiles(deleteFiles: Boolean) {
        _ui.update { it.copy(smartDupDeleteLocalFiles = deleteFiles) }
    }

    fun scanSmartDuplicates(
        scopePlaylistId: String? = _ui.value.smartDupScopePlaylistId,
        includeAudioFp: Boolean = _ui.value.smartDupIncludeAudioFp,
    ) {
        _ui.update {
            it.copy(
                smartDupLoading = true,
                smartDupGroups = emptyList(),
                smartDupProgressPhase = "Preparing scan…",
                smartDupProgressDone = 0,
                smartDupProgressTotal = 1,
            )
        }
        val cur = _ui.value
        viewModelScope.launch(Dispatchers.IO) {
            val plMap = HashMap<String, MutableList<String>>()
            for (pl in cur.playlists) {
                for (p in pl.paths) {
                    val list = plMap.getOrPut(normKey(p)) { mutableListOf() }
                    if (pl.name !in list) list.add(pl.name)
                }
            }
            val idx = cur.trackIndex
            val byNorm = LinkedHashMap<String, SmartTrackInput>()
            fun push(tr: Track) {
                val nk = normKey(tr.path)
                if (nk in byNorm) return
                byNorm[nk] = buildSmartInput(tr, cur, plMap[nk].orEmpty())
            }
            if (scopePlaylistId != null) {
                val pl = cur.playlists.find { it.id == scopePlaylistId }
                if (pl != null) {
                    for (p in pl.paths) {
                        idx[normKey(p)]?.let(::push)
                    }
                }
            } else {
                // Only scan actual library tracks and tracks referenced in playlists
                // (never orphan onlineTracks cache entries that aren't in any playlist)
                for (t in cur.localTracks) push(t)
                for (pl in cur.playlists) {
                    for (p in pl.paths) idx[normKey(p)]?.let(::push)
                }
            }
            val cacheFile = File(app.cacheDir, "audio_fp_v1.json")
            val groups = runCatching {
                SmartDuplicateDetector.findSmartDuplicates(
                    tracks = byNorm.values.toList(),
                    includeAudioFp = includeAudioFp,
                    cacheFile = cacheFile,
                    onProgress = { phase, done, total ->
                        _ui.update {
                            it.copy(
                                smartDupProgressPhase = phase,
                                smartDupProgressDone = done,
                                smartDupProgressTotal = total.coerceAtLeast(1),
                            )
                        }
                    },
                )
            }.getOrDefault(emptyList())
            _ui.update { it.copy(smartDupLoading = false, smartDupScanned = true, smartDupGroups = groups) }
        }
    }

    fun toggleSmartDupItem(groupIndex: Int, itemIndex: Int) {
        _ui.update { cur ->
            val updated = cur.smartDupGroups.mapIndexed { gi, g ->
                if (gi != groupIndex) g
                else g.copy(
                    items = g.items.mapIndexed { ii, it ->
                        if (ii == itemIndex) it.copy(remove = !it.remove) else it
                    }
                )
            }
            cur.copy(smartDupGroups = updated)
        }
    }

    fun toggleSmartDupGroupKeepAll(groupIndex: Int) {
        _ui.update { cur ->
            val updated = cur.smartDupGroups.mapIndexed { gi, g ->
                if (gi != groupIndex) g
                else {
                    val allKept = g.items.all { !it.remove }
                    g.copy(items = g.items.mapIndexed { ii, it -> it.copy(remove = if (allKept) ii > 0 else false) })
                }
            }
            cur.copy(smartDupGroups = updated)
        }
    }

    fun previewTrackByPath(path: String) {
        playTrackByPath(path)
    }

    fun executeSmartDuplicateCleanup() {
        val cur = _ui.value
        data class RemOp(val path: String, val localFilePath: String, val isOnline: Boolean, val keeper: String?)
        val toRemove = mutableListOf<RemOp>()
        for (g in cur.smartDupGroups) {
            val keeper = g.items.firstOrNull { !it.remove }?.path
            for (it in g.items) {
                if (it.remove) toRemove.add(RemOp(it.path, it.localFilePath, it.isOnline, keeper))
            }
        }
        if (toRemove.isEmpty()) {
            showToast("No tracks selected for removal")
            return
        }
        val deleteFiles = cur.smartDupDeleteLocalFiles
        val scopePl = cur.smartDupScopePlaylistId

        viewModelScope.launch(Dispatchers.IO) {
            var nextPlaylists = cur.playlists
            val nextOnline = cur.onlineTracks.toMutableMap()
            var nextFavs = cur.favorites
            val nextPlays = cur.plays.toMutableMap()
            var deletedFiles = 0

            for ((remPath, localFilePath, isOnline, keeper) in toRemove) {
                val remNorm = normKey(remPath)
                val keepNorm = keeper?.let { normKey(it) }

                nextPlaylists = nextPlaylists.map { pl ->
                    if (scopePl != null && pl.id != scopePl) pl
                    else {
                        val hasKeeper = keepNorm != null && pl.paths.any { normKey(it) == keepNorm }
                        var inserted = hasKeeper
                        val out = mutableListOf<String>()
                        for (p in pl.paths) {
                            if (normKey(p) == remNorm) {
                                if (!inserted && keeper != null) {
                                    out.add(keeper)
                                    inserted = true
                                }
                            } else {
                                out.add(p)
                            }
                        }
                        pl.copy(paths = out)
                    }
                }

                if (keeper != null) {
                    nextFavs = nextFavs.replacePath(remPath, keeper)
                    val oldPlay = nextPlays[remPath]
                    if (oldPlay != null && (oldPlay.count > 0L || oldPlay.secs > 0.0)) {
                        val existing = nextPlays[keeper] ?: PlayStat()
                        nextPlays[keeper] = PlayStat(
                            count = existing.count + oldPlay.count,
                            secs = existing.secs + oldPlay.secs,
                            last = maxOf(existing.last, oldPlay.last),
                        )
                    }
                }

                if (deleteFiles) {
                    if (!isOnline) {
                        val f = File(localFilePath.ifBlank { remPath })
                        if (f.isFile && runCatching { f.delete() }.getOrDefault(false)) {
                            deletedFiles++
                        }
                    } else {
                        val stillUsed = nextPlaylists.any { pl -> pl.paths.any { normKey(it) == remNorm } }
                        if (!stillUsed) {
                            nextOnline.entries.removeAll { normKey(it.key) == remNorm || normKey(it.value.path) == remNorm }
                        }
                    }
                    nextFavs = nextFavs.copy(
                        global = nextFavs.global.filterNot { normKey(it) == remNorm },
                        byPlaylist = nextFavs.byPlaylist.mapValues { (_, list) -> list.filterNot { normKey(it) == remNorm } },
                    )
                }
            }

            store.savePlaylists(nextPlaylists)
            store.saveOnlineTracks(nextOnline)
            store.saveFavorites(nextFavs)
            store.savePlays(nextPlays)

            _ui.update {
                it.copy(
                    playlists = nextPlaylists,
                    onlineTracks = nextOnline,
                    favorites = nextFavs,
                    plays = nextPlays,
                    duplicatesOpen = false,
                    smartDupGroups = emptyList(),
                    smartDupScanned = false,
                )
            }
            if (deleteFiles && deletedFiles > 0) {
                rescanLocalLibrary(silent = true)
            }
            scheduleAutoSync()
            withContext(Dispatchers.Main) {
                val msg = if (deleteFiles && deletedFiles > 0) {
                    "Cleaned ${toRemove.size} duplicate track(s) ($deletedFiles local file(s) deleted)"
                } else {
                    "Removed ${toRemove.size} duplicate track(s) from playlists"
                }
                showToast(msg)
            }
        }
    }

    fun dismissDuplicates() = _ui.update { it.copy(duplicatesOpen = false) }

    fun selectDuplicateKeep(groupIndex: Int, keepIndex: Int) {
        _ui.update { cur ->
            val updated = cur.duplicateGroups.mapIndexed { idx, g ->
                if (idx == groupIndex && keepIndex in g.paths.indices) g.copy(keepIndex = keepIndex) else g
            }
            cur.copy(duplicateGroups = updated)
        }
    }

    fun deleteDuplicateFiles() {
        val groups = _ui.value.duplicateGroups
        if (groups.isEmpty()) return
        viewModelScope.launch(Dispatchers.IO) {
            var removed = 0
            var freed = 0L
            for (g in groups) {
                g.paths.forEachIndexed { i, p ->
                    if (i != g.keepIndex) {
                        val f = File(p)
                        if (f.exists() && f.delete()) {
                            removed++
                            freed += g.bytes
                        }
                    }
                }
            }
            _ui.update { it.copy(duplicatesOpen = false, duplicateGroups = emptyList()) }
            rescanLocalLibrary(silent = true)
            withContext(Dispatchers.Main) {
                showToast("Removed $removed duplicate file(s) · freed ${formatBytes(freed)}")
            }
        }
    }

    // ─── Lyrics ──────────────────────────────────────────────────────────────

    fun loadLyrics(track: Track, forceRefresh: Boolean = false) {
        val s = _ui.value.settings
        _ui.update {
            it.copy(
                lyrics = LyricsState(
                    loading = true,
                    trackPath = track.path,
                    statusMessage = "Searching lyrics…",
                )
            )
        }
        viewModelScope.launch {
            val state = lyricsRepo.fetchLyrics(
                track = track,
                forceRefresh = forceRefresh,
                useLrclib = s.lyricsLrclib,
                useYoutubeCaptions = s.lyricsYoutubeCaptions,
                saveLocal = s.lyricsSaveLocal,
                preferredLang = s.lyricsLanguage,
                ytClient = yt,
            )
            _ui.update { cur ->
                if (playerState.value.currentTrack?.path == track.path || cur.lyrics.trackPath == track.path) {
                    cur.copy(lyrics = state)
                } else cur
            }
        }
    }

    // ─── Stats Reset, Portable Backup v2 & Local Snapshots ───────────────────

    fun resetListeningStats() {
        val now = System.currentTimeMillis()
        _ui.update {
            it.copy(
                plays = emptyMap(),
                dailyStats = emptyMap(),
                history = emptyList(),
                settings = it.settings.copy(statsResetAt = now, settingsUpdatedAt = now),
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            store.savePlays(emptyMap())
            store.saveDailyStats(emptyMap())
            store.saveHistory(emptyList())
            store.saveSettings(_ui.value.settings)
            val meta = store.loadSyncMeta().copy(
                deviceDaily = emptyMap(),
                lastDailyTotals = emptyMap(),
                statsResetAt = now,
            )
            store.saveSyncMeta(meta)
        }
        showToast("Listening stats reset")
    }

    fun refreshBackupAndStorageInfo() {
        viewModelScope.launch(Dispatchers.IO) {
            val snaps = store.listLocalSnapshots()
            val health = store.inspectStoreHealth()
            val (dlCount, dlBytes) = computeDownloadsUsage()
            _ui.update {
                it.copy(
                    localSnapshots = snaps,
                    storeHealth = health,
                    downloadsCount = dlCount,
                    downloadsBytes = dlBytes,
                )
            }
        }
    }

    fun buildExportBackupJson(): String {
        val u = _ui.value
        return store.buildBackupJson(
            settings = u.settings,
            playlists = u.playlists,
            favorites = u.favorites,
            follows = u.follows,
            plays = u.plays,
            dailyStats = u.dailyStats,
            history = u.history,
            blocked = u.blocked,
            online = u.onlineTracks,
        )
    }

    fun exportBackupToUri(uri: Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            val payload = buildExportBackupJson()
            val ok = runCatching {
                app.contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(payload.toByteArray(Charsets.UTF_8))
                }
            }.isSuccess
            withContext(Dispatchers.Main) {
                showToast(if (ok) "Portable backup exported (secrets omitted)" else "Failed to export backup")
            }
        }
    }

    fun importBackupFromUri(uri: Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            val raw = runCatching {
                app.contentResolver.openInputStream(uri)?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }
            }.getOrNull()
            if (raw.isNullOrBlank()) {
                withContext(Dispatchers.Main) { showToast("Could not read backup file") }
                return@launch
            }
            applyParsedBackup(store.parseBackupJson(raw))
        }
    }

    fun createLocalSnapshotNow() {
        viewModelScope.launch(Dispatchers.IO) {
            store.createLocalSnapshot(buildExportBackupJson())
            val snaps = store.listLocalSnapshots()
            _ui.update { it.copy(localSnapshots = snaps) }
            withContext(Dispatchers.Main) { showToast("Local snapshot saved (keeps last 5)") }
        }
    }

    fun restoreLocalSnapshot(path: String) {
        viewModelScope.launch(Dispatchers.IO) {
            applyParsedBackup(store.readLocalSnapshot(path))
        }
    }

    private suspend fun applyParsedBackup(parsedResult: Result<com.oniolivvs.musicplayer.model.PortableBackup>) {
        val backup = parsedResult.getOrElse { err ->
            withContext(Dispatchers.Main) { showToast("Invalid backup: ${err.localizedMessage ?: "error"}") }
            return
        }
        val curSettings = _ui.value.settings
        val nextSettings = store.applyPortableSettings(curSettings, backup.settings)
        val mergedOnline = _ui.value.onlineTracks + backup.online
        store.saveSettings(nextSettings)
        store.savePlaylists(backup.playlists)
        store.saveFavorites(backup.favorites)
        store.saveFollows(backup.follows)
        store.savePlays(backup.plays)
        store.saveDailyStats(backup.dailyStats)
        store.saveHistory(backup.history)
        store.saveBlocked(backup.blocked)
        store.saveOnlineTracks(mergedOnline)

        _ui.update {
            it.copy(
                settings = nextSettings,
                palette = defaultPaletteForAccent(nextSettings.accent, nextSettings.theme),
                playlists = backup.playlists,
                favorites = backup.favorites,
                follows = backup.follows,
                plays = backup.plays,
                dailyStats = backup.dailyStats,
                history = backup.history,
                blocked = backup.blocked,
                onlineTracks = mergedOnline,
            )
        }
        withContext(Dispatchers.Main) {
            showToast("Backup restored: ${backup.playlists.size} playlists · ${backup.plays.size} stats")
        }
    }

    // ─── Settings & Credentials ──────────────────────────────────────────────

    private fun updateSettings(touchPortableTimestamp: Boolean = true, transform: (AppSettings) -> AppSettings) {
        val base = transform(_ui.value.settings)
        val next = if (touchPortableTimestamp) base.copy(settingsUpdatedAt = System.currentTimeMillis()) else base
        _ui.update { it.copy(settings = next) }
        viewModelScope.launch(Dispatchers.IO) { store.saveSettings(next) }
        if (touchPortableTimestamp) scheduleAutoSync()
    }

    private fun scheduleAutoSync() {
        val st = _ui.value
        val active = st.settings.syncAuto && (
            (st.settings.syncGdriveEnabled && st.gdriveConnected) ||
                (st.settings.syncGithubEnabled && st.hasGithubToken)
            )
        if (!active) return
        autoSyncJob?.cancel()
        autoSyncJob = viewModelScope.launch {
            delay(25_000L)
            syncNow(silent = true)
        }
    }

    fun setTheme(themeKey: String) {
        updateSettings { it.copy(theme = themeKey) }
        lastPaletteArtUri = null
        refreshDynamicPalette(playerState.value.currentTrack?.artworkUri)
    }

    fun setAccent(accentKey: String) {
        updateSettings { it.copy(accent = accentKey) }
        lastPaletteArtUri = null
        refreshDynamicPalette(playerState.value.currentTrack?.artworkUri)
    }

    fun setFontFamily(fontKey: String) = updateSettings { it.copy(fontFamily = fontKey) }

    fun setArtworkTheme(enabled: Boolean) {
        updateSettings { it.copy(artworkTheme = enabled) }
        lastPaletteArtUri = null
        refreshDynamicPalette(playerState.value.currentTrack?.artworkUri)
    }

    fun setCustomWallpaper(uri: Uri?) {
        if (uri == null) {
            updateSettings { it.copy(bgImage = "") }
            showToast("Custom wallpaper cleared")
            return
        }
        viewModelScope.launch(Dispatchers.IO) {
            val dest = File(app.filesDir, "custom_wallpaper.jpg")
            val ok = runCatching {
                app.contentResolver.openInputStream(uri)?.use { inp ->
                    dest.outputStream().use { out -> inp.copyTo(out) }
                }
            }.isSuccess
            if (ok) {
                updateSettings { it.copy(bgImage = dest.absolutePath) }
                withContext(Dispatchers.Main) { showToast("Custom wallpaper applied") }
            }
        }
    }

    fun setBgBlur(blur: Int) = updateSettings { it.copy(bgBlur = blur.coerceIn(0, 40)) }
    fun setBgDim(dim: Int) = updateSettings { it.copy(bgDim = dim.coerceIn(0, 90)) }
    fun setCompactRows(enabled: Boolean) = updateSettings { it.copy(compactRows = enabled) }
    fun setRecoEnabled(enabled: Boolean) = updateSettings { it.copy(recoEnabled = enabled) }
    fun setResumePlayback(enabled: Boolean) = updateSettings { it.copy(resumePlayback = enabled) }
    fun setContinueWithLibrary(enabled: Boolean) = updateSettings { it.copy(continueWithLibrary = enabled) }
    fun setShuffleDefault(enabled: Boolean) = updateSettings { it.copy(shuffleDefault = enabled) }
    fun setRepeatDefault(mode: String) = updateSettings { it.copy(repeatDefault = mode) }
    fun setDownloadQuality(q: String) = updateSettings { it.copy(downloadQuality = q) }
    fun setAutoSaveImports(enabled: Boolean) = updateSettings { it.copy(autoSaveImports = enabled) }
    fun setAutoFollowImports(enabled: Boolean) = updateSettings { it.copy(autoFollowImports = enabled) }
    fun setAutoDownloadFollows(enabled: Boolean) = updateSettings { it.copy(autoDownloadFollows = enabled) }
    fun setAutoLyrics(enabled: Boolean) = updateSettings { it.copy(autoLyrics = enabled) }
    fun setLyricsSaveLocal(enabled: Boolean) = updateSettings { it.copy(lyricsSaveLocal = enabled) }
    fun setLyricsLrclib(enabled: Boolean) = updateSettings { it.copy(lyricsLrclib = enabled) }
    fun setLyricsYoutubeCaptions(enabled: Boolean) = updateSettings { it.copy(lyricsYoutubeCaptions = enabled) }
    fun setLyricsLanguage(lang: String) = updateSettings { it.copy(lyricsLanguage = lang) }
    fun setShowBlocked(enabled: Boolean) = updateSettings { it.copy(showBlocked = enabled) }

    fun setNormalize(enabled: Boolean) {
        updateSettings { it.copy(normalizeDefault = enabled) }
        playerController.setNormalization(enabled)
    }

    fun saveSpotifyCredentials(clientId: String, clientSecret: String) {
        runCatching {
            store.saveSpotifyCredentials(clientId, clientSecret)
            _ui.update { it.copy(hasSpotifyCreds = true) }
            showToast("Spotify API credentials encrypted in Android Keystore")
        }.onFailure {
            showToast("Invalid Spotify Client ID / Secret")
        }
    }

    fun clearSpotifyCredentials() {
        store.clearSpotifyCredentials()
        _ui.update { it.copy(hasSpotifyCreds = false) }
        showToast("Spotify credentials removed")
    }

    // ─── Unified Cloud Sync (Google Drive Direct OAuth 2.0 + GitHub Gist) ───

    fun setSyncAuto(enabled: Boolean) {
        updateSettings(touchPortableTimestamp = false) { it.copy(syncAuto = enabled) }
        if (enabled) scheduleAutoSync()
    }

    fun setGdriveEnabled(enabled: Boolean) {
        updateSettings(touchPortableTimestamp = false) {
            it.copy(syncGdriveEnabled = enabled, syncAuto = if (enabled) true else it.syncAuto)
        }
        if (enabled && _ui.value.gdriveConnected) scheduleAutoSync()
    }

    fun setGdriveClientId(clientId: String) {
        updateSettings(touchPortableTimestamp = false) { it.copy(syncGdriveClientId = clientId.trim()) }
    }

    fun setGdriveFolderName(folderName: String) {
        updateSettings(touchPortableTimestamp = false) {
            it.copy(
                syncGdriveFolderName = folderName.trim().ifBlank { GoogleDriveSyncClient.DEFAULT_GDRIVE_FOLDER },
                syncGdriveFolderId = "",
            )
        }
    }

    fun saveGdriveClientSecret(secret: String) {
        runCatching {
            store.saveGdriveClientSecret(secret)
            val hasSec = store.hasGdriveClientSecret() || GoogleDriveSyncClient.builtinClientSecret().isNotEmpty()
            _ui.update { it.copy(gdriveHasSecret = hasSec) }
            showToast(if (secret.isBlank()) "Google OAuth client secret cleared" else "Google OAuth client secret saved")
        }.onFailure { err ->
            showToast("Secret error: ${err.localizedMessage ?: "invalid"}")
        }
    }

    fun clearGdriveClientSecret() {
        store.clearGdriveClientSecret()
        val hasSec = GoogleDriveSyncClient.builtinClientSecret().isNotEmpty()
        _ui.update { it.copy(gdriveHasSecret = hasSec) }
        showToast("Google OAuth client secret cleared")
    }

    fun connectGoogleDrive() {
        if (_ui.value.gdriveWaiting) return
        val cur = _ui.value.settings
        _ui.update { it.copy(gdriveWaiting = true, gdriveError = null, syncStatus = "Opening browser for Google Drive sign-in…") }
        viewModelScope.launch {
            val secret = withContext(Dispatchers.IO) { store.loadGdriveClientSecret() }
            gdriveSync.authenticateWithLoopback(app, cur.syncGdriveClientId, secret)
                .onSuccess { tokens ->
                    withContext(Dispatchers.IO) { store.saveGdriveTokens(tokens) }
                    updateSettings(touchPortableTimestamp = false) {
                        it.copy(syncGdriveEnabled = true, syncAuto = true)
                    }
                    _ui.update {
                        it.copy(
                            gdriveWaiting = false,
                            gdriveConnected = true,
                            gdriveEmail = tokens.email,
                            gdriveSessionExpired = false,
                            gdriveError = null,
                            syncStatus = "Google Drive connected (${tokens.email.ifBlank { "ready" }})",
                        )
                    }
                    showToast("Google Drive connected — syncing…")
                    syncNow(silent = false)
                }
                .onFailure { err ->
                    val msg = err.localizedMessage ?: "Google Drive sign-in failed"
                    _ui.update {
                        it.copy(
                            gdriveWaiting = false,
                            gdriveError = msg,
                            syncStatus = "Google Drive: $msg",
                        )
                    }
                    showToast(msg)
                }
        }
    }

    fun cancelGoogleDriveAuth() {
        gdriveSync.cancelOAuth()
        _ui.update { it.copy(gdriveWaiting = false, syncStatus = "Google Drive sign-in cancelled") }
    }

    fun disconnectGoogleDrive() {
        gdriveSync.cancelOAuth()
        store.clearGdriveTokens()
        updateSettings(touchPortableTimestamp = false) {
            it.copy(syncGdriveEnabled = false, syncGdriveFolderId = "")
        }
        _ui.update {
            it.copy(
                gdriveWaiting = false,
                gdriveConnected = false,
                gdriveEmail = "",
                gdriveSessionExpired = false,
                gdriveError = null,
                syncStatus = "Disconnected from Google Drive",
            )
        }
        showToast("Google Drive disconnected")
    }

    fun saveGithubToken(token: String) {
        runCatching {
            store.saveGithubToken(token)
            updateSettings(touchPortableTimestamp = false) { it.copy(syncGithubEnabled = true, syncAuto = true) }
            _ui.update { it.copy(hasGithubToken = true, syncStatus = "GitHub token encrypted in Keystore") }
            showToast("GitHub token saved securely")
        }.onFailure { err ->
            showToast("Invalid token: ${err.localizedMessage ?: "error"}")
        }
    }

    fun clearGithubToken() {
        store.clearGithubToken()
        updateSettings(touchPortableTimestamp = false) { it.copy(syncGithubEnabled = false, syncGithubGistId = "") }
        _ui.update { it.copy(hasGithubToken = false, syncStatus = "Disconnected from GitHub Gist") }
        showToast("GitHub Sync disconnected")
    }

    fun syncNowWithGithub() = syncNow(silent = false)

    fun syncNow(silent: Boolean = false) {
        if (_ui.value.syncing) return
        val cur = _ui.value
        val gdTokens = store.loadGdriveTokens()
        val ghToken = store.loadGithubToken()
        val useGdrive = cur.settings.syncGdriveEnabled && gdTokens != null
        val useGithub = cur.settings.syncGithubEnabled && !ghToken.isNullOrBlank()
        if (!useGdrive && !useGithub) {
            if (!silent) showToast("Connect Google Drive or save a GitHub token first")
            return
        }
        _ui.update { it.copy(syncing = true, syncStatus = "Syncing cloud config & library…") }
        viewModelScope.launch {
            val meta = withContext(Dispatchers.IO) { store.loadSyncMeta() }
            val devId = cur.settings.deviceId.ifBlank { "android-device" }
            val updatedDeviceDaily = meta.deviceDaily.toMutableMap()
            updatedDeviceDaily[devId] = cur.dailyStats

            var workingSnap = SyncSnapshot(
                version = 1,
                updatedAt = System.currentTimeMillis(),
                deviceId = devId,
                settingsUpdatedAt = cur.settings.settingsUpdatedAt,
                settings = store.portableSettingsMap(cur.settings),
                playlists = cur.playlists,
                favorites = cur.favorites,
                follows = cur.follows,
                plays = cur.plays,
                dailyStats = cur.dailyStats,
                deviceDaily = updatedDeviceDaily,
                statsResetAt = maxOf(cur.settings.statsResetAt, meta.statsResetAt),
                history = cur.history,
                blocked = cur.blocked,
                online = cur.onlineTracks,
            )

            var nextGistId = cur.settings.syncGithubGistId
            var nextGdFolderId = cur.settings.syncGdriveFolderId
            var nextGdEmail = cur.gdriveEmail
            var gdExpired = cur.gdriveSessionExpired
            val parts = mutableListOf<String>()
            var anyOk = false

            if (useGdrive) {
                val gdSecret = withContext(Dispatchers.IO) { store.loadGdriveClientSecret() }
                gdriveSync.syncWithGoogleDrive(
                    tokens = gdTokens!!,
                    configuredClientId = cur.settings.syncGdriveClientId,
                    configuredClientSecret = gdSecret,
                    folderName = cur.settings.syncGdriveFolderName,
                    cachedFolderId = cur.settings.syncGdriveFolderId,
                    localSnapshot = workingSnap,
                ).onSuccess { res ->
                    anyOk = true
                    gdExpired = false
                    workingSnap = res.merged
                    nextGdFolderId = res.folderId
                    if (res.updatedTokens.email.isNotBlank()) nextGdEmail = res.updatedTokens.email
                    withContext(Dispatchers.IO) { store.saveGdriveTokens(res.updatedTokens) }
                    parts.add(res.summary)
                }.onFailure { err ->
                    val msg = err.localizedMessage ?: "Google Drive sync failed"
                    if (GoogleDriveSyncClient.isSessionExpiredError(msg)) gdExpired = true
                    parts.add("Google Drive: $msg")
                }
            }

            if (useGithub && !ghToken.isNullOrBlank()) {
                cloudSync.syncWithGithubGist(ghToken, cur.settings.syncGithubGistId, workingSnap)
                    .onSuccess { res ->
                        anyOk = true
                        workingSnap = res.merged
                        nextGistId = res.gistId
                        parts.add("GitHub Gist: ${res.merged.playlists.size} playlists · ${res.merged.favorites.global.size} favs")
                    }
                    .onFailure { err ->
                        parts.add("GitHub Gist: ${err.localizedMessage ?: "sync failed"}")
                    }
            }

            val summary = parts.joinToString(" · ").ifBlank { "Cloud sync complete" }
            if (anyOk) {
                val merged = workingSnap
                val baseSettings = if (merged.settings.isNotEmpty() && merged.settingsUpdatedAt > cur.settings.settingsUpdatedAt) {
                    store.applyPortableSettings(cur.settings, merged.settings, merged.settingsUpdatedAt)
                } else {
                    cur.settings
                }
                val nextSettings = baseSettings.copy(
                    syncGithubGistId = nextGistId,
                    syncGdriveFolderId = nextGdFolderId,
                    syncLastAt = System.currentTimeMillis(),
                    statsResetAt = merged.statsResetAt,
                )
                val nextMeta = meta.copy(
                    deviceId = devId,
                    lastSyncAt = System.currentTimeMillis(),
                    lastSummary = summary,
                    deviceDaily = merged.deviceDaily,
                    lastDailyTotals = merged.dailyStats,
                    statsResetAt = merged.statsResetAt,
                )
                withContext(Dispatchers.IO) {
                    store.saveSettings(nextSettings)
                    store.savePlaylists(merged.playlists)
                    store.saveFavorites(merged.favorites)
                    store.saveFollows(merged.follows)
                    store.savePlays(merged.plays)
                    store.saveDailyStats(merged.dailyStats)
                    store.saveHistory(merged.history)
                    store.saveBlocked(merged.blocked)
                    store.saveOnlineTracks(merged.online)
                    store.saveSyncMeta(nextMeta)
                }
                val nextPalette = defaultPaletteForAccent(nextSettings.accent, nextSettings.theme)
                _ui.update {
                    it.copy(
                        settings = nextSettings,
                        palette = nextPalette,
                        playlists = merged.playlists,
                        favorites = merged.favorites,
                        follows = merged.follows,
                        plays = merged.plays,
                        dailyStats = merged.dailyStats,
                        history = merged.history,
                        blocked = merged.blocked,
                        onlineTracks = merged.online,
                        gdriveEmail = nextGdEmail,
                        gdriveSessionExpired = gdExpired,
                        gdriveError = if (!gdExpired) null else it.gdriveError,
                        syncing = false,
                        syncStatus = summary,
                    )
                }
                if (nextSettings.playbackSpeed != cur.settings.playbackSpeed) {
                    withContext(Dispatchers.Main) {
                        playerController.setPlaybackSpeed(nextSettings.playbackSpeed)
                    }
                }
                if (!silent) showToast(summary)
            } else {
                _ui.update {
                    it.copy(
                        syncing = false,
                        gdriveSessionExpired = gdExpired,
                        syncStatus = summary,
                    )
                }
                if (!silent) showToast(summary)
            }
        }
    }

    // ─── In-App Android Release Update Checker ───────────────────────────────

    fun checkAndroidUpdate() {
        if (_ui.value.updateChecking) return
        _ui.update { it.copy(updateChecking = true) }
        viewModelScope.launch {
            yt.checkAndroidUpdate(BuildConfig.VERSION_NAME)
                .onSuccess { info ->
                    _ui.update { it.copy(updateChecking = false, updateInfo = info) }
                    if (info == null) {
                        showToast("No Android release found")
                    } else if (info.isNewer) {
                        showToast("New build available: ${info.tag}")
                    } else {
                        showToast("You are on the latest Android test build (${BuildConfig.VERSION_NAME})")
                    }
                }
                .onFailure { err ->
                    _ui.update { it.copy(updateChecking = false) }
                    showToast("Update check failed: ${err.localizedMessage ?: "network error"}")
                }
        }
    }
}
