package com.oniolivvs.musicplayer.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import kotlin.math.max
import kotlin.math.roundToLong

/**
 * Core data models — JSON field names stay 100% wire-compatible with
 * Music Player Windows (`music-player-sync.json`, Portable Backup v2, `playlists.json`,
 * `favorites.json`, `plays.json`, `daily_stats.json`, `online.json`, `follows.json`, `blocked.json`).
 */
@Serializable
data class Track(
    val path: String,
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    @SerialName("duration_secs") val durationSecs: Long = 0L,
    val gain: Float = 1.0f,
    val thumbnail: String = "",
    val views: Long = 0L,
    val contentUri: String = "",
    val localFile: String = "",
) {
    val isOnline: Boolean
        get() = path.startsWith("yt:") && localFile.isBlank()

    val videoId: String?
        get() = ytIdForPath(path)

    val displayTitle: String
        get() = title.trim().ifEmpty {
            path.substringAfterLast('/').substringAfterLast('\\').substringBeforeLast('.')
                .ifEmpty { "Unknown Track" }
        }

    val displayArtist: String
        get() = artist.trim().ifEmpty { "Unknown Artist" }

    /** Mirrors Windows `LibTrack::display_album()`: hides empty or `"YouTube"` placeholder cleanly. */
    val displayAlbum: String
        get() {
            val cleaned = album.trim()
            return if (cleaned.isEmpty() || cleaned.equals("youtube", ignoreCase = true)) {
                "—"
            } else {
                cleaned
            }
        }

    val mediaUri: String
        get() = when {
            localFile.isNotBlank() -> "file://$localFile"
            contentUri.isNotBlank() -> contentUri
            path.startsWith("yt:") -> "ytstream://video/${path.removePrefix("yt:")}"
            path.startsWith("content://") || path.startsWith("file://") || path.startsWith("http") -> path
            else -> "file://$path"
        }

    val artworkUri: String?
        get() = thumbnail.trim().ifEmpty {
            videoId?.let { "https://i.ytimg.com/vi/$it/hqdefault.jpg" }
        }
}

@Serializable
data class Playlist(
    val id: String,
    val name: String,
    val paths: List<String> = emptyList(),
    val downloadDir: String? = null,
    val sourceUrl: String? = null,
)

@Serializable
data class FavoritesStore(
    val global: List<String> = emptyList(),
    val byPlaylist: Map<String, List<String>> = emptyMap(),
) {
    fun isFavorite(path: String): Boolean {
        val k = normKey(path)
        return global.any { normKey(it) == k }
    }

    fun isFavoriteInPlaylist(playlistId: String, path: String): Boolean {
        val k = normKey(path)
        return byPlaylist[playlistId]?.any { normKey(it) == k } == true
    }

    fun toggleGlobal(path: String): FavoritesStore {
        val k = normKey(path)
        val next = if (isFavorite(path)) {
            global.filterNot { normKey(it) == k }
        } else {
            listOf(path) + global
        }
        return copy(global = next)
    }

    fun toggleInPlaylist(playlistId: String, path: String): FavoritesStore {
        val k = normKey(path)
        val current = byPlaylist[playlistId].orEmpty()
        val updated = if (current.any { normKey(it) == k }) {
            current.filterNot { normKey(it) == k }
        } else {
            listOf(path) + current
        }
        val nextMap = byPlaylist.toMutableMap()
        if (updated.isEmpty()) nextMap.remove(playlistId) else nextMap[playlistId] = updated
        return copy(byPlaylist = nextMap)
    }

    fun replacePath(oldPath: String, newPath: String): FavoritesStore {
        val oldK = normKey(oldPath)
        val nextGlobal = global.map { if (normKey(it) == oldK) newPath else it }.distinctBy { normKey(it) }
        val nextByPl = byPlaylist.mapValues { (_, list) ->
            list.map { if (normKey(it) == oldK) newPath else it }.distinctBy { normKey(it) }
        }
        return copy(global = nextGlobal, byPlaylist = nextByPl)
    }
}

@Serializable
data class PlayStat(
    val count: Long = 0L,
    val secs: Double = 0.0,
    val last: Long = 0L,
)

@Serializable
data class DailyListeningStat(
    val plays: Long = 0L,
    val secs: Double = 0.0,
)

@Serializable
data class HistoryEntry(
    val path: String,
    val at: Long,
)

@Serializable
data class FollowEntry(
    val id: String = "",
    val url: String = "",
    val name: String = "",
    val playlistId: String = "",
    val autoDownload: Boolean = false,
    val lastCheck: Long = 0L,
    val lastCount: Int = 0,
)

@Serializable
data class PlaybackSaved(
    val queuePaths: List<String> = emptyList(),
    val currentIndex: Int = 0,
    val positionMs: Long = 0L,
    val savedAt: Long = 0L,
)

@Serializable
data class AppSettings(
    val theme: String = "dark",
    val accent: String = "violet",
    val fontFamily: String = "jakarta",
    val artworkTheme: Boolean = true,
    val bgImage: String = "",
    val bgBlur: Int = 18,
    val bgDim: Int = 45,
    val compactRows: Boolean = false,
    val recoEnabled: Boolean = true,
    val normalizeDefault: Boolean = true,
    val resumePlayback: Boolean = true,
    val continueWithLibrary: Boolean = true,
    val shuffleDefault: Boolean = false,
    val repeatDefault: String = "off",
    val playbackSpeed: Float = 1.0f,
    val downloadQuality: String = "best",
    val autoSaveImports: Boolean = false,
    val autoFollowImports: Boolean = true,
    val autoDownloadFollows: Boolean = false,
    val autoLyrics: Boolean = true,
    val lyricsSaveLocal: Boolean = true,
    val lyricsLrclib: Boolean = true,
    val lyricsYoutubeCaptions: Boolean = true,
    val lyricsLanguage: String = "auto",
    val showBlocked: Boolean = false,
    val ytView: String = "list",
    val syncAuto: Boolean = false,
    val playlistDedupOnAdd: Boolean = true,
    val syncGithubEnabled: Boolean = false,
    val syncGithubGistId: String = "",
    val syncGdriveEnabled: Boolean = false,
    val syncGdriveClientId: String = "",
    val syncGdriveFolderName: String = "MusicPlayer-Sync",
    val syncGdriveFolderId: String = "",
    val syncLastAt: Long = 0L,
    val settingsUpdatedAt: Long = 0L,
    val deviceId: String = "",
    val statsResetAt: Long = 0L,
)

@Serializable
data class GoogleDriveTokens(
    val accessToken: String = "",
    val refreshToken: String = "",
    val expiresAt: Long = 0L,
    val email: String = "",
)

@Serializable
data class LocalSyncMeta(
    val deviceId: String = "",
    val lastSyncAt: Long = 0L,
    val lastSummary: String = "",
    val deviceDaily: Map<String, Map<String, DailyListeningStat>> = emptyMap(),
    val lastDailyTotals: Map<String, DailyListeningStat> = emptyMap(),
    val statsResetAt: Long = 0L,
)

/** Wire-compatible with Music Player Windows `SyncSnapshot` (`music-player-sync.json`, schema v1). */
@Serializable
data class SyncSnapshot(
    val version: Int = 1,
    val updatedAt: Long = 0L,
    val deviceId: String = "",
    val settingsUpdatedAt: Long = 0L,
    val settings: Map<String, JsonElement> = emptyMap(),
    val playlists: List<Playlist> = emptyList(),
    val favorites: FavoritesStore = FavoritesStore(),
    val follows: List<FollowEntry> = emptyList(),
    val plays: Map<String, PlayStat> = emptyMap(),
    val dailyStats: Map<String, DailyListeningStat> = emptyMap(),
    val deviceDaily: Map<String, Map<String, DailyListeningStat>> = emptyMap(),
    val statsResetAt: Long = 0L,
    val history: List<HistoryEntry> = emptyList(),
    val blocked: List<String> = emptyList(),
    val online: Map<String, Track> = emptyMap(),
)

/** Wire-compatible with Music Player Windows Portable Backup v2 (`music-player-backup-*.json`). */
@Serializable
data class PortableBackup(
    val version: Int = 2,
    val exportedAt: Long = 0L,
    val deviceId: String = "",
    val settings: Map<String, JsonElement> = emptyMap(),
    val playlists: List<Playlist> = emptyList(),
    val favorites: FavoritesStore = FavoritesStore(),
    val follows: List<FollowEntry> = emptyList(),
    val plays: Map<String, PlayStat> = emptyMap(),
    val dailyStats: Map<String, DailyListeningStat> = emptyMap(),
    val history: List<HistoryEntry> = emptyList(),
    val blocked: List<String> = emptyList(),
    val online: Map<String, Track> = emptyMap(),
)

data class LyricLine(
    val timeMs: Long,
    val text: String,
)

data class LyricsState(
    val loading: Boolean = false,
    val synced: Boolean = false,
    val source: String = "",
    val lines: List<LyricLine> = emptyList(),
    val plainText: String = "",
    val statusMessage: String = "",
    val trackPath: String = "",
)

data class PlaylistHit(
    val id: String,
    val url: String,
    val title: String,
    val author: String,
    val thumbnail: String,
    val count: Int = 0,
)

data class SearchBundle(
    val videos: List<Track> = emptyList(),
    val playlists: List<PlaylistHit> = emptyList(),
)

data class YouTubeFeedSection(
    val title: String,
    val subtitle: String,
    val tracks: List<Track>,
)

data class PlaylistImportResult(
    val title: String,
    val author: String,
    val url: String,
    val tracks: List<Track>,
)

data class SpotifyExtTrack(
    val title: String,
    val artist: String,
    val album: String = "",
    val durationSecs: Long = 0L,
)

data class SpotifyImportResult(
    val name: String,
    val sourceUrl: String,
    val tracks: List<SpotifyExtTrack>,
)

enum class ImportUrlKind(val label: String) {
    SPOTIFY("Detected: Spotify link"),
    YOUTUBE_PLAYLIST("Detected: YouTube playlist"),
    YOUTUBE_VIDEO("Detected: Single YouTube track"),
    TEXT_LIST("Detected: Text track list"),
    UNKNOWN("Paste a YouTube, Spotify URL or Artist - Title list"),
}

data class ImportProgressState(
    val busy: Boolean = false,
    val status: String = "",
    val fraction: Float = 0f,
    val error: Boolean = false,
)

data class AltPickerState(
    val sourcePath: String,
    val sourceTitle: String,
    val loading: Boolean = true,
    val candidates: List<Track> = emptyList(),
    val error: String? = null,
)

data class DuplicateGroup(
    val hash: String,
    val bytes: Long,
    val paths: List<String>,
    val keepIndex: Int = 0,
)

enum class SmartMatchKind(val label: String) {
    SAME_VIDEO("Same video"),
    METADATA("Title & duration"),
    AUDIO("Audio match"),
    HYBRID("Hybrid (title + audio)"),
}

data class SmartTrackInput(
    val path: String,
    val localFilePath: String = "",
    val title: String,
    val artist: String,
    val durationSecs: Long,
    val isOnline: Boolean,
    val fileBytes: Long,
    val ext: String,
    val ytId: String?,
    val playlists: List<String>,
    val playCount: Long,
    val isFavorite: Boolean,
)

data class SmartDupItem(
    val path: String,
    val localFilePath: String = "",
    val title: String,
    val artist: String,
    val durationSecs: Long,
    val isOnline: Boolean,
    val fileBytes: Long,
    val ext: String,
    val ytId: String?,
    val playlists: List<String>,
    val playCount: Long,
    val isFavorite: Boolean,
    val remove: Boolean,
)

data class SmartDupGroup(
    val matchKind: SmartMatchKind,
    val confidence: Int,
    val reason: String,
    val items: List<SmartDupItem>,
)

data class LocalSnapshotInfo(
    val name: String,
    val path: String,
    val bytes: Long,
    val modifiedAt: Long,
)

data class StoreFileHealth(
    val name: String,
    val bytes: Long,
    val hasBackup: Boolean,
)

data class AndroidReleaseInfo(
    val tag: String,
    val name: String,
    val url: String,
    val apkUrl: String,
    val apkSize: Long,
    val isNewer: Boolean,
)

data class StatLeaderboardRow(
    val key: String,
    val label: String,
    val sub: String,
    val plays: Long,
    val secs: Double,
    val artworkUri: String? = null,
)

data class ArtistSpotlight(
    val name: String,
    val plays: Long,
    val secs: Double,
    val distinctTracks: Int,
    val sharePct: Int,
)

data class DayPartCounts(
    val morning: Int = 0,   // 06..11
    val afternoon: Int = 0, // 12..17
    val evening: Int = 0,   // 18..23
    val night: Int = 0,     // 00..05
) {
    val total: Int get() = morning + afternoon + evening + night
}

data class StatsSummary(
    val totalPlays: Long = 0L,
    val totalSecs: Double = 0.0,
    val distinctTracks: Int = 0,
    val distinctArtists: Int = 0,
    val favoritesCount: Int = 0,
    val libraryCount: Int = 0,
    val playedInLibraryCount: Int = 0,
    val coveragePct: Int = 0,
    val playsLast7d: Long = 0L,
    val secsLast7d: Double = 0.0,
    val avgMinsPerPlay: Double = 0.0,
    val avgMinsPerActiveDay: Double = 0.0,
    val activeDaysCount: Int = 0,
    val currentStreakDays: Int = 0,
    val peakDayLabel: String = "",
    val peakDayPlays: Long = 0L,
    val topTrack: StatLeaderboardRow? = null,
    val topArtist: ArtistSpotlight? = null,
    val topTracks: List<StatLeaderboardRow> = emptyList(),
    val topArtists: List<StatLeaderboardRow> = emptyList(),
    val topPlaylists: List<StatLeaderboardRow> = emptyList(),
    val topAlbums: List<StatLeaderboardRow> = emptyList(),
    val leastTracks: List<StatLeaderboardRow> = emptyList(),
    val trend14d: List<Pair<String, DailyListeningStat>> = emptyList(),
    val dayParts: DayPartCounts = DayPartCounts(),
)

data class DownloadProgress(
    val videoId: String,
    val title: String,
    val fraction: Float = 0f,
    val status: String = "Downloading…",
    val done: Boolean = false,
    val error: String? = null,
)

enum class SleepTimerMode(val label: String, val minutes: Int) {
    OFF("Off", 0),
    MIN_15("15 min", 15),
    MIN_30("30 min", 30),
    MIN_45("45 min", 45),
    MIN_60("60 min", 60),
    END_OF_TRACK("End of track", -1),
}

enum class RepeatMode {
    OFF, ALL, ONE;

    fun next(): RepeatMode = when (this) {
        OFF -> ALL
        ALL -> ONE
        ONE -> OFF
    }
}

enum class SortMode(val label: String) {
    DEFAULT("Default"),
    TITLE("Title"),
    ARTIST("Artist"),
    RECENT("Most Played"),
    DURATION("Duration"),
}

enum class AppTab(val label: String) {
    LIBRARY("Library"),
    YOUTUBE("YouTube"),
    PLAYLISTS("Playlists"),
    MORE("Stats & More"),
}

fun classifyImportUrl(raw: String): ImportUrlKind {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return ImportUrlKind.UNKNOWN
    if (trimmed.contains("open.spotify.com/", ignoreCase = true) ||
        trimmed.startsWith("spotify:", ignoreCase = true)
    ) {
        return ImportUrlKind.SPOTIFY
    }
    val hasList = trimmed.contains("list=", ignoreCase = true) ||
        ((trimmed.startsWith("PL") || trimmed.startsWith("OLAK")) && trimmed.length in 12..64 && !trimmed.contains(' '))
    if (hasList && (trimmed.contains("youtube.com", ignoreCase = true) ||
            trimmed.contains("youtu.be", ignoreCase = true) ||
            !trimmed.contains("://"))
    ) {
        return ImportUrlKind.YOUTUBE_PLAYLIST
    }
    if (trimmed.contains("youtube.com/", ignoreCase = true) ||
        trimmed.contains("youtu.be/", ignoreCase = true) ||
        isValidVideoId(trimmed)
    ) {
        return ImportUrlKind.YOUTUBE_VIDEO
    }
    val lines = trimmed.lines().map { it.trim() }.filter { it.isNotEmpty() }
    if (lines.any { it.contains(" - ") || it.contains(" — ") } || lines.size >= 2) {
        return ImportUrlKind.TEXT_LIST
    }
    return ImportUrlKind.UNKNOWN
}

fun ytIdForPath(path: String): String? {
    val trimmed = path.trim()
    if (trimmed.startsWith("yt:")) {
        val id = trimmed.removePrefix("yt:").trim()
        if (isValidVideoId(id)) return id
    }
    if (trimmed.startsWith("ytstream://")) {
        val cleaned = trimmed.removePrefix("ytstream://").trimStart('/')
        val id = if (cleaned.startsWith("video/")) cleaned.removePrefix("video/").substringBefore('/') else cleaned.substringBefore('/')
        if (isValidVideoId(id)) return id
    }
    // Also detect `[11-char-id]` in downloaded filenames (matches Desktop `yt_id_for_path`)
    val base = trimmed.substringAfterLast('/').substringAfterLast('\\')
    val open = base.lastIndexOf('[')
    val close = base.lastIndexOf(']')
    if (open >= 0 && close > open + 1) {
        val id = base.substring(open + 1, close)
        if (isValidVideoId(id)) return id
    }
    return null
}

fun isValidVideoId(id: String): Boolean =
    id.length == 11 && id.all { it.isLetterOrDigit() || it == '-' || it == '_' }

fun normKey(path: String): String =
    path.trim().replace('\\', '/').lowercase()

fun formatDuration(totalSecs: Long): String {
    val s = max(0L, totalSecs)
    val h = s / 3600
    val m = (s % 3600) / 60
    val sec = s % 60
    return if (h > 0) {
        "%d:%02d:%02d".format(h, m, sec)
    } else {
        "%d:%02d".format(m, sec)
    }
}

fun formatDurationMs(ms: Long): String = formatDuration((max(0L, ms) / 1000.0).roundToLong())

fun formatTotalMinutes(secs: Double): String {
    val totalMins = (secs / 60.0).roundToLong().coerceAtLeast(0L)
    val h = totalMins / 60
    val m = totalMins % 60
    return when {
        h >= 1 -> "${h}h ${m}m"
        totalMins >= 1 -> "${totalMins}m"
        else -> "${secs.roundToLong().coerceAtLeast(0L)}s"
    }
}

fun formatBytes(bytes: Long): String = when {
    bytes >= 1024L * 1024L * 1024L -> "%.2f GB".format(bytes / (1024.0 * 1024.0 * 1024.0))
    bytes >= 1024L * 1024L -> "%.1f MB".format(bytes / (1024.0 * 1024.0))
    bytes >= 1024L -> "%.1f KB".format(bytes / 1024.0)
    else -> "$bytes B"
}

fun formatViews(views: Long): String = when {
    views <= 0L -> ""
    views >= 1_000_000_000L -> "%.1fB views".format(views / 1_000_000_000.0)
    views >= 1_000_000L -> "%.1fM views".format(views / 1_000_000.0)
    views >= 1_000L -> "%.1fK views".format(views / 1_000.0)
    else -> "$views views"
}

fun todayDayKey(): String =
    LocalDate.now(ZoneOffset.UTC).format(DateTimeFormatter.ISO_LOCAL_DATE)

fun hourOfTimestamp(ms: Long): Int =
    Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault()).hour

fun sanitizeFilename(raw: String): String {
    val cleaned = buildString {
        for (ch in raw) {
            if (ch.isLetterOrDigit() || ch == ' ' || ch == '-' || ch == '_' || ch == '.') {
                append(ch)
            } else {
                append('_')
            }
        }
    }.trim(' ', '.', '_')
    return cleaned.take(100).ifEmpty { "track" }
}
