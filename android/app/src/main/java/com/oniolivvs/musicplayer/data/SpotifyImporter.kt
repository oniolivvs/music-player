package com.oniolivvs.musicplayer.data

import android.util.Base64
import com.oniolivvs.musicplayer.model.SpotifyExtTrack
import com.oniolivvs.musicplayer.model.SpotifyImportResult
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.FormBody
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.IOException
import kotlin.math.abs

/**
 * Native Kotlin port of Windows `src-tauri/src/importer.rs`:
 *
 * Reads public Spotify playlists, albums, or tracks (or pasted `"Artist - Title"` text lists)
 * without DRM bypass, then matches each entry to the closest public YouTube audio track:
 * 1. Optional user Spotify Client ID/Secret -> official Spotify Web API.
 * 2. Keyless embed page -> anonymous `accessToken` -> official paginated Web API (up to 3000 tracks).
 * 3. Keyless fallback -> `<script id="__NEXT_DATA__">` embed `trackList`.
 * 4. Plain-text `"Artist - Title"` fallback.
 */
class SpotifyImporter(
    private val http: OkHttpClient,
) {
    private val json = Json { ignoreUnknownKeys = true; isLenient = true }

    companion object {
        private const val UA =
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36"

        /** Parses `(kind, id)` from `open.spotify.com/(intl-xx/)?(playlist|album|track)/<id>` or `spotify:kind:id`. */
        fun parseSpotifyRef(url: String): Pair<String, String>? {
            val trimmed = url.trim()
            if (trimmed.startsWith("spotify:", ignoreCase = true)) {
                val parts = trimmed.split(':')
                if (parts.size >= 3) {
                    val kind = parts[1].lowercase()
                    val id = parts[2].takeWhile { it.isLetterOrDigit() }
                    if (kind in setOf("playlist", "album", "track") && id.length >= 10) {
                        return kind to id
                    }
                }
            }
            for (kind in listOf("playlist", "album", "track")) {
                val needle = "$kind/"
                val pos = trimmed.indexOf(needle, ignoreCase = true)
                if (pos >= 0) {
                    val id = trimmed.substring(pos + needle.length).takeWhile { it.isLetterOrDigit() }
                    if (id.length >= 10) return kind to id
                }
            }
            return null
        }

        /** Parses pasted plain-text lists (`Artist - Title`, numbered lists, etc.). */
        fun parseTextTrackList(raw: String): List<SpotifyExtTrack> {
            return raw.lineSequence()
                .map { it.trim().replace(Regex("^\\d+[.)]\\s+"), "") }
                .filter { it.length >= 3 }
                .mapNotNull { line ->
                    val sep = when {
                        line.contains(" - ") -> " - "
                        line.contains(" — ") -> " — "
                        line.contains(" – ") -> " – "
                        else -> null
                    }
                    if (sep != null) {
                        val parts = line.split(sep, limit = 2)
                        val artist = parts[0].trim()
                        val title = parts[1].trim()
                        if (title.isNotEmpty()) SpotifyExtTrack(title = title, artist = artist) else null
                    } else {
                        SpotifyExtTrack(title = line, artist = "")
                    }
                }
                .take(500)
                .toList()
        }

        /**
         * Scores YouTube search results against a Spotify track (matching Windows `alternative`
         * matching heuristics: close duration, avoid unwanted covers/nightcore/8D unless requested).
         */
        fun pickBestYouTubeMatch(ext: SpotifyExtTrack, candidates: List<Track>): Track? {
            if (candidates.isEmpty()) return null
            val qLow = "${ext.artist} ${ext.title}".lowercase()
            val unwantedTerms = listOf("nightcore", "slowed", "reverb", "8d audio", "karaoke", "instrumental", "cover")
                .filterNot { qLow.contains(it) }

            return candidates.maxByOrNull { cand ->
                var score = 0.0
                val titleLow = cand.title.lowercase()
                val artistLow = cand.artist.lowercase()

                if (ext.title.isNotBlank() && titleLow.contains(ext.title.lowercase().take(24))) score += 40.0
                val firstArtist = ext.artist.split(',', '&').firstOrNull()?.trim()?.lowercase().orEmpty()
                if (firstArtist.length >= 2 && (artistLow.contains(firstArtist) || titleLow.contains(firstArtist))) {
                    score += 30.0
                }
                if (artistLow.endsWith(" - topic") || titleLow.contains("official audio")) score += 18.0
                if (ext.durationSecs > 0 && cand.durationSecs > 0) {
                    val diff = abs(ext.durationSecs - cand.durationSecs)
                    score += when {
                        diff <= 3L -> 30.0
                        diff <= 8L -> 20.0
                        diff <= 20L -> 8.0
                        diff > 60L -> -35.0
                        else -> -10.0
                    }
                }
                for (bad in unwantedTerms) {
                    if (titleLow.contains(bad)) score -= 28.0
                }
                score
            }
        }

        internal fun extractNextData(html: String): String? {
            val pos = html.indexOf("__NEXT_DATA__")
            if (pos < 0) return null
            val start = html.indexOf('>', pos)
            if (start < 0) return null
            val end = html.indexOf("</script>", start + 1)
            if (end < 0) return null
            return html.substring(start + 1, end)
        }

        internal fun extractAccessToken(html: String): String? {
            val needle = "\"accessToken\":\""
            val pos = html.indexOf(needle)
            if (pos < 0) return null
            val start = pos + needle.length
            val end = html.indexOf('"', start)
            if (end < 0) return null
            val tok = html.substring(start, end)
            return if (tok.length > 20 && !tok.contains('\\')) tok else null
        }

        internal fun parseEmbedNextData(root: JsonObject, sourceUrl: String): SpotifyImportResult? {
            fun findEntity(el: JsonElement?): JsonObject? = when (el) {
                is JsonObject -> {
                    val tl = el["trackList"] as? JsonArray
                    if (tl != null && tl.isNotEmpty()) el else el.values.firstNotNullOfOrNull { findEntity(it) }
                }
                is JsonArray -> el.firstNotNullOfOrNull { findEntity(it) }
                else -> null
            }

            val entity = findEntity(root) ?: return null
            val name = entity["name"]?.jsonPrimitive?.contentOrNull
                ?: entity["title"]?.jsonPrimitive?.contentOrNull
                ?: "Spotify Playlist"
            val list = entity["trackList"]?.jsonArray ?: return null
            val tracks = list.mapNotNull { item ->
                val obj = item.jsonObject
                val title = obj["title"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                if (title.isEmpty()) return@mapNotNull null
                val artist = obj["subtitle"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                val durSecs = (obj["duration"]?.jsonPrimitive?.longOrNull ?: 0L) / 1000L
                SpotifyExtTrack(title = title, artist = artist, durationSecs = durSecs)
            }
            if (tracks.isEmpty()) return null
            return SpotifyImportResult(name = name.trim(), sourceUrl = sourceUrl, tracks = tracks)
        }
    }

    suspend fun importSpotifyUrl(
        url: String,
        clientId: String? = null,
        clientSecret: String? = null,
    ): Result<SpotifyImportResult> = withContext(Dispatchers.IO) {
        runCatching {
            val (kind, id) = parseSpotifyRef(url)
                ?: throw IOException("Not a valid Spotify playlist, album, or track URL.")

            // 1. User-configured official Spotify credentials
            if (!clientId.isNullOrBlank() && !clientSecret.isNullOrBlank()) {
                val tok = runCatching { fetchClientToken(clientId.trim(), clientSecret.trim()) }.getOrNull()
                if (!tok.isNullOrBlank()) {
                    val apiRes = runCatching { fetchViaWebApi(tok, kind, id, url) }.getOrNull()
                    if (apiRes != null && apiRes.tracks.isNotEmpty()) return@runCatching apiRes
                }
            }

            // 2. Public embed page -> anonymous bearer token -> paginated Web API
            val embedUrl = "https://open.spotify.com/embed/$kind/$id"
            val req = Request.Builder()
                .url(embedUrl)
                .header("User-Agent", UA)
                .get()
                .build()
            val html = http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) throw IOException("Spotify embed HTTP ${resp.code}")
                resp.body?.string().orEmpty()
            }

            extractAccessToken(html)?.let { anonTok ->
                val apiRes = runCatching { fetchViaWebApi(anonTok, kind, id, url) }.getOrNull()
                if (apiRes != null && apiRes.tracks.isNotEmpty()) return@runCatching apiRes
            }

            // 3. Fallback: parse __NEXT_DATA__ embedded trackList
            val nextJson = extractNextData(html)
                ?: throw IOException("Could not read Spotify page (private playlist? Try pasting 'Artist - Title' lines instead).")
            val root = json.parseToJsonElement(nextJson).jsonObject
            parseEmbedNextData(root, url)
                ?: throw IOException("No tracks found (private or empty Spotify playlist?).")
        }
    }

    suspend fun resolveTracksOnYouTube(
        extTracks: List<SpotifyExtTrack>,
        yt: YouTubeClient,
        onProgress: (resolved: Int, total: Int, currentLabel: String) -> Unit,
    ): List<Track> = withContext(Dispatchers.IO) {
        val out = mutableListOf<Track>()
        val total = extTracks.size
        for ((index, ext) in extTracks.withIndex()) {
            val label = if (ext.artist.isNotBlank()) "${ext.artist} - ${ext.title}" else ext.title
            onProgress(index, total, label)
            val query = if (ext.artist.isNotBlank()) "${ext.artist} ${ext.title} audio" else ext.title
            val bundle = yt.search(query).getOrNull()
            val best = bundle?.videos?.let { pickBestYouTubeMatch(ext, it) }
            if (best != null) {
                out.add(
                    best.copy(
                        title = ext.title.ifBlank { best.title },
                        artist = ext.artist.ifBlank { best.artist },
                        album = ext.album.ifBlank { best.album },
                    )
                )
            }
        }
        onProgress(total, total, "Done")
        out
    }

    private fun fetchClientToken(id: String, secret: String): String {
        val auth = Base64.encodeToString("$id:$secret".toByteArray(Charsets.UTF_8), Base64.NO_WRAP)
        val req = Request.Builder()
            .url("https://accounts.spotify.com/api/token")
            .header("Authorization", "Basic $auth")
            .header("User-Agent", UA)
            .post(FormBody.Builder().add("grant_type", "client_credentials").build())
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw IOException("Spotify auth HTTP ${resp.code}")
            val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
            return root["access_token"]?.jsonPrimitive?.contentOrNull
                ?: throw IOException("Missing Spotify access_token")
        }
    }

    private fun apiGet(token: String, url: String): JsonObject {
        val req = Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $token")
            .header("User-Agent", UA)
            .get()
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw IOException("Spotify API HTTP ${resp.code}")
            return json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
        }
    }

    private fun parseApiTrack(obj: JsonObject, fallbackAlbum: String = ""): SpotifyExtTrack? {
        val t = obj["track"] as? JsonObject ?: obj
        val title = t["name"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
        if (title.isEmpty()) return null
        val artist = (t["artists"] as? JsonArray)?.mapNotNull {
            (it as? JsonObject)?.get("name")?.jsonPrimitive?.contentOrNull
        }?.joinToString(", ").orEmpty()
        val album = (t["album"] as? JsonObject)?.get("name")?.jsonPrimitive?.contentOrNull.orEmpty()
            .ifBlank { fallbackAlbum }
        val durSecs = (t["duration_ms"]?.jsonPrimitive?.longOrNull ?: 0L) / 1000L
        return SpotifyExtTrack(title = title, artist = artist, album = album, durationSecs = durSecs)
    }

    private fun fetchViaWebApi(token: String, kind: String, id: String, sourceUrl: String): SpotifyImportResult {
        return when (kind) {
            "playlist" -> {
                val meta = apiGet(token, "https://api.spotify.com/v1/playlists/$id?fields=name")
                val name = meta["name"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty().ifEmpty { "Spotify Playlist" }
                val tracks = mutableListOf<SpotifyExtTrack>()
                var offset = 0
                while (offset < 3000) {
                    val page = apiGet(
                        token,
                        "https://api.spotify.com/v1/playlists/$id/tracks?limit=100&offset=$offset&fields=total,items(track(name,duration_ms,artists(name),album(name)))",
                    )
                    val items = page["items"]?.jsonArray.orEmpty()
                    if (items.isEmpty()) break
                    items.forEach { el ->
                        (el as? JsonObject)?.let { parseApiTrack(it) }?.let { tracks.add(it) }
                    }
                    offset += items.size
                    val total = page["total"]?.jsonPrimitive?.longOrNull?.toInt() ?: 0
                    if (offset >= total) break
                }
                SpotifyImportResult(name = name, sourceUrl = sourceUrl, tracks = tracks)
            }
            "album" -> {
                val meta = apiGet(token, "https://api.spotify.com/v1/albums/$id")
                val name = meta["name"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty().ifEmpty { "Spotify Album" }
                val tracksObj = meta["tracks"]?.jsonObject
                val tracks = mutableListOf<SpotifyExtTrack>()
                tracksObj?.get("items")?.jsonArray.orEmpty().forEach { el ->
                    (el as? JsonObject)?.let { parseApiTrack(it, fallbackAlbum = name) }?.let { tracks.add(it) }
                }
                val total = tracksObj?.get("total")?.jsonPrimitive?.longOrNull?.toInt() ?: tracks.size
                var offset = tracks.size
                while (offset < total && offset < 1000) {
                    val page = apiGet(token, "https://api.spotify.com/v1/albums/$id/tracks?limit=50&offset=$offset")
                    val items = page["items"]?.jsonArray.orEmpty()
                    if (items.isEmpty()) break
                    items.forEach { el ->
                        (el as? JsonObject)?.let { parseApiTrack(it, fallbackAlbum = name) }?.let { tracks.add(it) }
                    }
                    offset += items.size
                }
                SpotifyImportResult(name = name, sourceUrl = sourceUrl, tracks = tracks)
            }
            else -> {
                val tObj = apiGet(token, "https://api.spotify.com/v1/tracks/$id")
                val track = parseApiTrack(tObj) ?: throw IOException("Could not read Spotify track")
                SpotifyImportResult(name = track.title, sourceUrl = sourceUrl, tracks = listOf(track))
            }
        }
    }
}
