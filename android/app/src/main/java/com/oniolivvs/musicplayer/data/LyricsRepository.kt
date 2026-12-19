package com.oniolivvs.musicplayer.data

import com.oniolivvs.musicplayer.model.LyricLine
import com.oniolivvs.musicplayer.model.LyricsState
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.sanitizeFilename
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.util.regex.Pattern

/**
 * LRCLIB synchronized lyrics engine + local `.lrc` cache, mirroring Windows `lyrics.rs`.
 */
class LyricsRepository(
    private val cacheDir: File,
    private val http: OkHttpClient,
) {
    private val json = Json { ignoreUnknownKeys = true; isLenient = true }

    companion object {
        private val LRC_TAG = Pattern.compile("\\[(\\d{1,3}):(\\d{2})(?:[.:](\\d{1,3}))?]")

        /** Parses standard `[mm:ss.xx]` LRC timestamps (including multi-tag lines) sorted by time. */
        fun parseLrc(raw: String): List<LyricLine> {
            val out = mutableListOf<LyricLine>()
            for (line in raw.lineSequence()) {
                val matcher = LRC_TAG.matcher(line)
                val stamps = mutableListOf<Long>()
                var lastEnd = 0
                while (matcher.find()) {
                    val min = matcher.group(1)?.toLongOrNull() ?: 0L
                    val sec = matcher.group(2)?.toLongOrNull() ?: 0L
                    val fracStr = matcher.group(3).orEmpty()
                    val ms = when (fracStr.length) {
                        0 -> 0L
                        1 -> (fracStr.toLongOrNull() ?: 0L) * 100L
                        2 -> (fracStr.toLongOrNull() ?: 0L) * 10L
                        else -> fracStr.take(3).toLongOrNull() ?: 0L
                    }
                    stamps.add(min * 60_000L + sec * 1000L + ms)
                    lastEnd = matcher.end()
                }
                if (stamps.isEmpty()) continue
                val text = line.substring(lastEnd).trim()
                if (text.isEmpty()) continue
                for (ts in stamps) {
                    out.add(LyricLine(timeMs = ts, text = text))
                }
            }
            return out.sortedBy { it.timeMs }
        }

        /** Binary search returning index of active lyric line for `positionMs`, or -1 before first line. */
        fun activeLineIndex(lines: List<LyricLine>, positionMs: Long): Int {
            if (lines.isEmpty()) return -1
            var lo = 0
            var hi = lines.size - 1
            var best = -1
            while (lo <= hi) {
                val mid = (lo + hi) ushr 1
                if (lines[mid].timeMs <= positionMs + 120L) {
                    best = mid
                    lo = mid + 1
                } else {
                    hi = mid - 1
                }
            }
            return best
        }

        internal fun cleanTrackTitle(raw: String): String {
            var s = raw
                .replace(Regex("\\s*\\((?:official|music|lyric|audio|mv|hd|4k|ver\\.?[^)]*)[^)]*\\)", RegexOption.IGNORE_CASE), "")
                .replace(Regex("\\s*\\[(?:official|original|mv|pv|hd|4k|full)[^]]*]", RegexOption.IGNORE_CASE), "")
                .trim()
            // Trim trailing YouTube MV/trailer suffixes like `-Your name. Music Video edition- ...`
            val dashIdx = s.indexOf(" -")
            if (dashIdx >= 2) s = s.substring(0, dashIdx).trim()
            val jpDash = s.indexOf("予告")
            if (jpDash >= 2) s = s.substring(0, jpDash).trim()
            return s.trim(' ', '-', '—', '/')
        }
    }

    private fun cacheFileFor(track: Track): File {
        if (!cacheDir.exists()) cacheDir.mkdirs()
        val key = sanitizeFilename("${track.displayArtist}_${track.displayTitle}")
        return File(cacheDir, "$key.lrc")
    }

    suspend fun fetchLyrics(
        track: Track,
        forceRefresh: Boolean = false,
        useLrclib: Boolean = true,
        useYoutubeCaptions: Boolean = true,
        saveLocal: Boolean = true,
        preferredLang: String = "auto",
        ytClient: com.oniolivvs.musicplayer.youtube.YouTubeClient? = null,
    ): LyricsState = withContext(Dispatchers.IO) {
        val file = cacheFileFor(track)
        if (!forceRefresh && file.exists()) {
            val cached = runCatching { file.readText() }.getOrNull().orEmpty()
            if (cached.isNotBlank()) {
                val parsed = parseLrc(cached)
                if (parsed.isNotEmpty()) {
                    return@withContext LyricsState(
                        synced = true,
                        source = "Local cache",
                        lines = parsed,
                        trackPath = track.path,
                    )
                }
                return@withContext LyricsState(
                    synced = false,
                    source = "Local cache",
                    plainText = cached,
                    trackPath = track.path,
                )
            }
        }

        val title = cleanTrackTitle(track.displayTitle)
        val artist = track.artist.trim()
        val album = track.album.trim().takeUnless {
            it.equals("unknown album", ignoreCase = true) || it.equals("youtube", ignoreCase = true)
        }.orEmpty()

        if (useLrclib) {
            val exact = queryLrclibGet(title, artist, album, track.durationSecs)
            if (exact != null) {
                return@withContext saveAndBuild(track, file, exact, saveLocal)
            }
            val searched = queryLrclibSearch(title, artist, track.durationSecs)
            if (searched != null) {
                return@withContext saveAndBuild(track, file, searched, saveLocal)
            }
        }

        val vid = track.videoId
        if (useYoutubeCaptions && vid != null && ytClient != null) {
            val ytLines = ytClient.fetchYouTubeCaptions(vid, preferredLang)
            if (ytLines.isNotEmpty()) {
                if (saveLocal) {
                    val lrc = ytLines.joinToString("\n") { line ->
                        val min = line.timeMs / 60_000L
                        val sec = (line.timeMs % 60_000L) / 1000L
                        val cs = (line.timeMs % 1000L) / 10L
                        "[%02d:%02d.%02d]%s".format(min, sec, cs, line.text)
                    }
                    runCatching { file.writeText(lrc) }
                }
                return@withContext LyricsState(
                    synced = true,
                    source = "YouTube Captions",
                    lines = ytLines,
                    trackPath = track.path,
                )
            }
        }

        LyricsState(
            loading = false,
            synced = false,
            source = "",
            statusMessage = "No lyrics available for this track.",
            trackPath = track.path,
        )
    }

    private data class RawLyrics(val synced: String?, val plain: String?, val instrumental: Boolean)

    private fun queryLrclibGet(title: String, artist: String, album: String, durationSecs: Long): RawLyrics? {
        if (title.isBlank()) return null
        return runCatching {
            val urlBuilder = "https://lrclib.net/api/get".toHttpUrl().newBuilder()
                .addQueryParameter("track_name", title)
            if (artist.isNotBlank()) urlBuilder.addQueryParameter("artist_name", artist)
            if (album.isNotBlank()) urlBuilder.addQueryParameter("album_name", album)
            if (durationSecs > 0) urlBuilder.addQueryParameter("duration", durationSecs.toString())

            val req = Request.Builder()
                .url(urlBuilder.build())
                .header("User-Agent", "MusicPlayerAndroid/0.24.8")
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val obj = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                RawLyrics(
                    synced = obj["syncedLyrics"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" },
                    plain = obj["plainLyrics"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" },
                    instrumental = obj["instrumental"]?.jsonPrimitive?.content == "true",
                )
            }
        }.getOrNull()
    }

    private fun queryLrclibSearch(title: String, artist: String, durationSecs: Long): RawLyrics? {
        val q = listOf(title, artist).filter { it.isNotBlank() }.joinToString(" ").trim()
        if (q.isBlank()) return null
        return runCatching {
            val url = "https://lrclib.net/api/search".toHttpUrl().newBuilder()
                .addQueryParameter("q", q)
                .build()
            val req = Request.Builder()
                .url(url)
                .header("User-Agent", "MusicPlayerAndroid/0.24.8")
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val arr = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonArray
                if (arr.isEmpty()) return null
                // Prefer synced lyrics whose duration is closest to our track.
                val best = arr.map { it.jsonObject }.sortedBy { item ->
                    val hasSynced = if (!item["syncedLyrics"]?.jsonPrimitive?.content.isNullOrBlank()) 0 else 10_000
                    val dur = item["duration"]?.jsonPrimitive?.content?.toDoubleOrNull()?.toLong() ?: 0L
                    val diff = if (durationSecs > 0 && dur > 0) kotlin.math.abs(dur - durationSecs).toInt() else 0
                    hasSynced + diff
                }.first()
                RawLyrics(
                    synced = best["syncedLyrics"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" },
                    plain = best["plainLyrics"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() && it != "null" },
                    instrumental = best["instrumental"]?.jsonPrimitive?.content == "true",
                )
            }
        }.getOrNull()
    }

    private fun saveAndBuild(track: Track, file: File, raw: RawLyrics, saveLocal: Boolean): LyricsState {
        if (!raw.synced.isNullOrBlank()) {
            if (saveLocal) runCatching { file.writeText(raw.synced) }
            val lines = parseLrc(raw.synced)
            if (lines.isNotEmpty()) {
                return LyricsState(
                    synced = true,
                    source = "LRCLIB",
                    lines = lines,
                    trackPath = track.path,
                )
            }
        }
        if (!raw.plain.isNullOrBlank()) {
            if (saveLocal) runCatching { file.writeText(raw.plain) }
            return LyricsState(
                synced = false,
                source = "LRCLIB",
                plainText = raw.plain,
                trackPath = track.path,
            )
        }
        val msg = if (raw.instrumental) {
            "Instrumental track — no vocals."
        } else {
            "No lyrics available for this track."
        }
        return LyricsState(
            synced = false,
            source = "",
            statusMessage = msg,
            trackPath = track.path,
        )
    }
}
