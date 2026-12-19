package com.oniolivvs.musicplayer.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import kotlin.math.max
import kotlin.math.roundToLong

/**
 * Core data models — JSON field names stay 100% wire-compatible with
 * Music Player Windows (`music-player-sync.json`, `playlists.json`, `favorites.json`,
 * `plays.json`, `daily_stats.json`, `online.json`) so GitHub Gist Sync merges seamlessly.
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

    fun toggleGlobal(path: String): FavoritesStore {
        val k = normKey(path)
        val next = if (isFavorite(path)) {
            global.filterNot { normKey(it) == k }
        } else {
            listOf(path) + global
        }
        return copy(global = next)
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
    val lastCheck: Long = 0L,
)

@Serializable
data class AppSettings(
    val artworkTheme: Boolean = true,
    val normalizeDefault: Boolean = true,
    val accent: String = "violet",
    val downloadQuality: String = "best",
    val autoLyrics: Boolean = true,
    val syncAuto: Boolean = false,
    val syncGithubEnabled: Boolean = false,
    val syncGithubGistId: String = "",
    val syncLastAt: Long = 0L,
    val settingsUpdatedAt: Long = 0L,
    val deviceId: String = "",
    val statsResetAt: Long = 0L,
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

data class PlaylistImportResult(
    val title: String,
    val author: String,
    val url: String,
    val tracks: List<Track>,
)

data class DownloadProgress(
    val videoId: String,
    val title: String,
    val fraction: Float = 0f,
    val status: String = "Downloading…",
    val done: Boolean = false,
    val error: String? = null,
)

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

fun ytIdForPath(path: String): String? {
    val trimmed = path.trim()
    if (trimmed.startsWith("yt:")) {
        val id = trimmed.removePrefix("yt:").trim()
        if (isValidVideoId(id)) return id
    }
    if (trimmed.startsWith("ytstream://")) {
        val id = trimmed.removePrefix("ytstream://").trim()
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

fun formatViews(views: Long): String = when {
    views <= 0L -> ""
    views >= 1_000_000_000L -> "%.1fB views".format(views / 1_000_000_000.0)
    views >= 1_000_000L -> "%.1fM views".format(views / 1_000_000.0)
    views >= 1_000L -> "%.1fK views".format(views / 1_000.0)
    else -> "$views views"
}

fun todayDayKey(): String =
    LocalDate.now(ZoneOffset.UTC).format(DateTimeFormatter.ISO_LOCAL_DATE)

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
