package com.oniolivvs.musicplayer.youtube

import com.oniolivvs.musicplayer.model.PlaylistHit
import com.oniolivvs.musicplayer.model.PlaylistImportResult
import com.oniolivvs.musicplayer.model.SearchBundle
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.isValidVideoId
import com.oniolivvs.musicplayer.model.sanitizeFilename
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import okhttp3.Dns
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.regex.Pattern

/**
 * Pure-Kotlin native YouTube Innertube client — zero `yt-dlp`, zero Python, zero WebView.
 *
 * Uses YouTube's `ANDROID_VR` client for `/youtubei/v1/player` (yields direct audio/mp4 &
 * audio/webm streams with no JS signature descrambling and no PO token) and `WEB` client
 * for `/youtubei/v1/search` and `/youtubei/v1/browse` (playlist import).
 */
class YouTubeClient(
    private val http: OkHttpClient = defaultOkHttp(),
) {
    companion object {
        const val VISIONOS_VERSION = "0.1"
        const val VISIONOS_UA =
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15"
        const val VR_VERSION = "1.65.10"
        const val VR_UA =
            "com.google.android.apps.youtube.vr.oculus/$VR_VERSION (Linux; U; Android 12L; en_US; Quest 3 Build/SQ3A.220605.009.A1) gzip"
        const val IOS_VERSION = "20.10.4"
        const val IOS_UA =
            "com.google.ios.youtube/$IOS_VERSION (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)"
        const val WEB_VERSION = "2.20250410.01.00"
        const val WEB_UA =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36"

        private val JSON_MEDIA = "application/json; charset=utf-8".toMediaType()
        private const val SEARCH_TTL_MS = 10 * 60 * 1000L
        private const val PLAYER_TTL_MS = 20 * 60 * 1000L
        private const val VISITOR_TTL_MS = 3 * 60 * 60 * 1000L

        fun defaultOkHttp(): OkHttpClient = OkHttpClient.Builder()
            .connectTimeout(12, TimeUnit.SECONDS)
            .readTimeout(25, TimeUnit.SECONDS)
            .writeTimeout(15, TimeUnit.SECONDS)
            .retryOnConnectionFailure(true)
            .build()

        /** Checks whether a googlevideo URL's `ip=` query param is IPv6, IPv4, or absent. */
        fun urlWantsIpv6(url: String): Boolean? {
            val q = url.substringAfter('?', "")
            if (q.isEmpty()) return null
            for (kv in q.split('&')) {
                if (kv.startsWith("ip=")) {
                    val v = kv.removePrefix("ip=")
                    return v.contains(':') || v.contains("%3A", ignoreCase = true)
                }
            }
            return null
        }

        /** Pin DNS resolution to match googlevideo's IPv4/IPv6 binding (prevents dual-stack 403s). */
        fun clientForMediaUrl(base: OkHttpClient, url: String): OkHttpClient {
            val wantV6 = urlWantsIpv6(url) ?: return base
            return base.newBuilder()
                .dns(object : Dns {
                    override fun lookup(hostname: String): List<InetAddress> {
                        val all = Dns.SYSTEM.lookup(hostname)
                        val filtered = all.filter { addr ->
                            if (wantV6) addr is Inet6Address else addr is Inet4Address
                        }
                        return filtered.ifEmpty { all }
                    }
                })
                .build()
        }

        private val VISITOR_REGEX = Pattern.compile("\"visitorData\"\\s*:\\s*\"([^\"]+)\"")
        private val YT_VIDEO_URL_REGEX =
            Pattern.compile("(?:v=|youtu\\.be/|shorts/|embed/)([A-Za-z0-9_-]{11})")
        private val YT_PLAYLIST_URL_REGEX =
            Pattern.compile("[?&]list=([A-Za-z0-9_-]{12,64})")

        fun extractVideoId(input: String): String? {
            val trimmed = input.trim()
            if (isValidVideoId(trimmed)) return trimmed
            val m = YT_VIDEO_URL_REGEX.matcher(trimmed)
            return if (m.find()) m.group(1) else null
        }

        fun extractPlaylistId(input: String): String? {
            val trimmed = input.trim()
            val m = YT_PLAYLIST_URL_REGEX.matcher(trimmed)
            if (m.find()) return m.group(1)
            if ((trimmed.startsWith("PL") || trimmed.startsWith("OLAK") || trimmed.startsWith("RD")) &&
                trimmed.length in 12..64 &&
                trimmed.all { it.isLetterOrDigit() || it == '-' || it == '_' }
            ) {
                return trimmed
            }
            return null
        }

        /** Pure parser for `/youtubei/v1/player` JSON — unit-tested offline. */
        internal fun parsePlayerResponse(json: JsonObject, videoId: String, userAgent: String = VR_UA): ResolvedPlayer {
            val statusObj = json["playabilityStatus"]?.jsonObject
            val status = statusObj?.get("status")?.jsonPrimitive?.contentOrNull.orEmpty()
            if (status.isNotEmpty() && status != "OK") {
                val reason = statusObj?.get("reason")?.jsonPrimitive?.contentOrNull
                    ?: "Stream unavailable ($status)"
                throw IOException(reason)
            }
            val adaptive = json["streamingData"]?.jsonObject
                ?.get("adaptiveFormats")?.jsonArray
                ?: throw IOException("No adaptive audio formats returned")

            val formats = adaptive.mapNotNull { el ->
                val obj = el.jsonObject
                val mime = obj["mimeType"]?.jsonPrimitive?.contentOrNull.orEmpty()
                if (!mime.startsWith("audio/")) return@mapNotNull null
                val url = obj["url"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                val bitrate = obj["bitrate"]?.jsonPrimitive?.longOrNull ?: 0L
                val contentLen = obj["contentLength"]?.jsonPrimitive?.contentOrNull?.toLongOrNull()
                    ?: obj["contentLength"]?.jsonPrimitive?.longOrNull
                AudioFormat(
                    url = url,
                    mimeType = mime,
                    bitrate = bitrate,
                    contentLength = contentLen,
                    isMp4 = mime.contains("audio/mp4"),
                    userAgent = userAgent,
                )
            }
            if (formats.isEmpty()) throw IOException("No direct audio stream found")

            val details = json["videoDetails"]?.jsonObject
            val title = details?.get("title")?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                .ifEmpty { videoId }
            val author = details?.get("author")?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
            val dur = details?.get("lengthSeconds")?.jsonPrimitive?.contentOrNull?.toLongOrNull() ?: 0L
            return ResolvedPlayer(
                videoId = videoId,
                title = title,
                artist = author,
                durationSecs = dur,
                formats = formats.sortedBy { it.bitrate },
            )
        }

        internal fun pickBestFormat(player: ResolvedPlayer, preferMp4: Boolean = true, maxKbps: Int? = null): AudioFormat {
            val pool = if (preferMp4) {
                player.formats.filter { it.isMp4 }.ifEmpty { player.formats }
            } else {
                player.formats
            }
            if (maxKbps != null && maxKbps > 0) {
                val capBps = maxKbps.toLong() * 1000L
                return pool.lastOrNull { it.bitrate <= capBps } ?: pool.first()
            }
            return pool.last()
        }

        /** Pure parser for `/youtubei/v1/search` JSON — extracts videos + playlists cleanly. */
        internal fun parseSearchResponse(root: JsonObject): SearchBundle {
            val videos = mutableListOf<Track>()
            val playlists = mutableListOf<PlaylistHit>()
            val seenVids = HashSet<String>()
            val seenPls = HashSet<String>()

            fun walk(el: JsonElement?) {
                when (el) {
                    is JsonArray -> el.forEach { walk(it) }
                    is JsonObject -> {
                        el["videoRenderer"]?.jsonObject?.let { vr ->
                            parseVideoRenderer(vr)?.let { tr ->
                                if (seenVids.add(tr.path)) videos.add(tr)
                            }
                        }
                        el["playlistRenderer"]?.jsonObject?.let { pr ->
                            parsePlaylistRenderer(pr)?.let { pl ->
                                if (seenPls.add(pl.id)) playlists.add(pl)
                            }
                        }
                        el["lockupViewModel"]?.jsonObject?.let { lm ->
                            parseLockupPlaylist(lm)?.let { pl ->
                                if (seenPls.add(pl.id)) playlists.add(pl)
                            }
                        }
                        for ((k, v) in el) {
                            if (k != "videoRenderer" && k != "playlistRenderer" && k != "lockupViewModel") {
                                walk(v)
                            }
                        }
                    }
                    else -> Unit
                }
            }
            walk(root)
            return SearchBundle(videos = videos.take(30), playlists = playlists.take(12))
        }

        private fun textOf(obj: JsonElement?): String {
            if (obj == null) return ""
            if (obj is JsonPrimitive) return obj.contentOrNull.orEmpty()
            if (obj is JsonObject) {
                obj["simpleText"]?.jsonPrimitive?.contentOrNull?.let { return it }
                obj["content"]?.jsonPrimitive?.contentOrNull?.let { return it }
                obj["runs"]?.jsonArray?.let { runs ->
                    return runs.mapNotNull { it.jsonObject["text"]?.jsonPrimitive?.contentOrNull }
                        .joinToString("")
                }
            }
            return ""
        }

        private fun parseDurationText(raw: String): Long {
            val parts = raw.trim().split(":").mapNotNull { it.toLongOrNull() }
            return when (parts.size) {
                2 -> parts[0] * 60 + parts[1]
                3 -> parts[0] * 3600 + parts[1] * 60 + parts[2]
                else -> 0L
            }
        }

        private fun parseViewsText(raw: String): Long {
            val digits = raw.filter { it.isDigit() }
            return digits.toLongOrNull() ?: 0L
        }

        private fun parseVideoRenderer(vr: JsonObject): Track? {
            val id = vr["videoId"]?.jsonPrimitive?.contentOrNull ?: return null
            if (!isValidVideoId(id)) return null
            val title = textOf(vr["title"]).trim()
            if (title.isEmpty()) return null
            val artist = textOf(vr["ownerText"]).ifEmpty { textOf(vr["longBylineText"]) }.trim()
            val dur = parseDurationText(textOf(vr["lengthText"]))
            val views = parseViewsText(textOf(vr["viewCountText"]))
            val thumb = vr["thumbnail"]?.jsonObject?.get("thumbnails")?.jsonArray
                ?.lastOrNull()?.jsonObject?.get("url")?.jsonPrimitive?.contentOrNull
                ?: "https://i.ytimg.com/vi/$id/hqdefault.jpg"
            return Track(
                path = "yt:$id",
                title = title,
                artist = artist,
                album = "",
                durationSecs = dur,
                thumbnail = thumb,
                views = views,
            )
        }

        private fun parsePlaylistRenderer(pr: JsonObject): PlaylistHit? {
            val id = pr["playlistId"]?.jsonPrimitive?.contentOrNull ?: return null
            val title = textOf(pr["title"]).trim().ifEmpty { return null }
            val author = textOf(pr["shortBylineText"]).ifEmpty { textOf(pr["longBylineText"]) }.trim()
            val count = pr["videoCount"]?.jsonPrimitive?.contentOrNull?.filter { it.isDigit() }?.toIntOrNull() ?: 0
            val thumb = pr["thumbnails"]?.jsonArray?.firstOrNull()?.jsonObject
                ?.get("thumbnails")?.jsonArray?.lastOrNull()?.jsonObject
                ?.get("url")?.jsonPrimitive?.contentOrNull.orEmpty()
            return PlaylistHit(
                id = id,
                url = "https://www.youtube.com/playlist?list=$id",
                title = title,
                author = author,
                thumbnail = thumb,
                count = count,
            )
        }

        private fun parseLockupPlaylist(lm: JsonObject): PlaylistHit? {
            val contentType = lm["contentType"]?.jsonPrimitive?.contentOrNull.orEmpty()
            if (!contentType.contains("PLAYLIST", ignoreCase = true)) return null
            val id = lm["contentId"]?.jsonPrimitive?.contentOrNull ?: return null
            val meta = lm["metadata"]?.jsonObject?.get("lockupMetadataViewModel")?.jsonObject ?: return null
            val title = textOf(meta["title"]).trim().ifEmpty { return null }
            val thumb = lm["contentImage"]?.jsonObject
                ?.get("collectionThumbnailViewModel")?.jsonObject
                ?.get("primaryThumbnail")?.jsonObject
                ?.get("thumbnailViewModel")?.jsonObject
                ?.get("image")?.jsonObject
                ?.get("sources")?.jsonArray?.lastOrNull()?.jsonObject
                ?.get("url")?.jsonPrimitive?.contentOrNull.orEmpty()
            return PlaylistHit(
                id = id,
                url = "https://www.youtube.com/playlist?list=$id",
                title = title,
                author = "",
                thumbnail = thumb,
                count = 0,
            )
        }

        internal fun parsePlaylistBrowse(root: JsonObject, playlistId: String): PlaylistImportResult {
            val headerTitle = root["header"]?.jsonObject
                ?.get("playlistHeaderRenderer")?.jsonObject
                ?.get("title")?.let { textOf(it) }
                ?.takeIf { it.isNotBlank() }
                ?: root["metadata"]?.jsonObject
                    ?.get("playlistMetadataRenderer")?.jsonObject
                    ?.get("title")?.jsonPrimitive?.contentOrNull
                ?: "YouTube Playlist"

            val headerAuthor = root["header"]?.jsonObject
                ?.get("playlistHeaderRenderer")?.jsonObject
                ?.get("ownerText")?.let { textOf(it) }
                .orEmpty()

            val tracks = mutableListOf<Track>()
            val seen = HashSet<String>()
            fun walk(el: JsonElement?) {
                when (el) {
                    is JsonArray -> el.forEach { walk(it) }
                    is JsonObject -> {
                        el["playlistVideoRenderer"]?.jsonObject?.let { pvr ->
                            val id = pvr["videoId"]?.jsonPrimitive?.contentOrNull ?: return@let
                            if (!isValidVideoId(id) || !seen.add(id)) return@let
                            val title = textOf(pvr["title"]).trim()
                            if (title.isEmpty() || title == "[Deleted video]" || title == "[Private video]") return@let
                            val artist = textOf(pvr["shortBylineText"]).trim()
                            val dur = pvr["lengthSeconds"]?.jsonPrimitive?.contentOrNull?.toLongOrNull()
                                ?: parseDurationText(textOf(pvr["lengthText"]))
                            val thumb = pvr["thumbnail"]?.jsonObject?.get("thumbnails")?.jsonArray
                                ?.lastOrNull()?.jsonObject?.get("url")?.jsonPrimitive?.contentOrNull
                                ?: "https://i.ytimg.com/vi/$id/hqdefault.jpg"
                            tracks.add(
                                Track(
                                    path = "yt:$id",
                                    title = title,
                                    artist = artist,
                                    album = "",
                                    durationSecs = dur,
                                    thumbnail = thumb,
                                )
                            )
                        }
                        for ((k, v) in el) {
                            if (k != "playlistVideoRenderer") walk(v)
                        }
                    }
                    else -> Unit
                }
            }
            walk(root)
            return PlaylistImportResult(
                title = headerTitle,
                author = headerAuthor,
                url = "https://www.youtube.com/playlist?list=$playlistId",
                tracks = tracks,
            )
        }
    }

    data class AudioFormat(
        val url: String,
        val mimeType: String,
        val bitrate: Long,
        val contentLength: Long?,
        val isMp4: Boolean,
        val userAgent: String = VR_UA,
    )

    data class ResolvedPlayer(
        val videoId: String,
        val title: String,
        val artist: String,
        val durationSecs: Long,
        val formats: List<AudioFormat>,
    )

    private data class CacheEntry<T>(val value: T, val expiresAt: Long)

    private val json = Json { ignoreUnknownKeys = true; isLenient = true }
    private val searchCache = ConcurrentHashMap<String, CacheEntry<SearchBundle>>()
    private val playerCache = ConcurrentHashMap<String, CacheEntry<ResolvedPlayer>>()

    @Volatile
    private var cachedVisitor: CacheEntry<String>? = null

    private fun fetchVisitorDataSync(): String {
        val now = System.currentTimeMillis()
        cachedVisitor?.let { if (now < it.expiresAt) return it.value }

        // Homepage `visitorData` with `SOCS=CAI` bypasses EU cookie-consent redirect and
        // yields a valid token accepted by both `ANDROID_VR` 1.65+ and `IOS` Innertube clients.
        try {
            val req = Request.Builder()
                .url("https://www.youtube.com/")
                .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0")
                .header("Accept-Language", "en")
                .header("Cookie", "SOCS=CAI")
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (resp.isSuccessful) {
                    val body = resp.body?.string().orEmpty()
                    val m = VISITOR_REGEX.matcher(body)
                    if (m.find()) {
                        val vd = m.group(1).orEmpty()
                        if (vd.length >= 10) {
                            cachedVisitor = CacheEntry(vd, now + VISITOR_TTL_MS)
                            return vd
                        }
                    }
                }
            }
        } catch (_: Exception) {
        }
        return ""
    }

    fun invalidatePlayer(videoId: String) {
        playerCache.remove(videoId)
    }

    /** Blocking resolution used by Media3 `ResolvingDataSource` on ExoPlayer's background IO thread. */
    @Throws(IOException::class)
    fun resolveStreamUrlBlocking(videoId: String, forceRefresh: Boolean = false, preferMp4: Boolean = true): AudioFormat {
        val player = fetchPlayerBlocking(videoId, forceRefresh)
        return pickBestFormat(player, preferMp4 = preferMp4)
    }

    private enum class PlayerProfile { VISIONOS, ANDROID_VR, IOS }

    @Throws(IOException::class)
    fun fetchPlayerBlocking(videoId: String, forceRefresh: Boolean = false): ResolvedPlayer {
        val now = System.currentTimeMillis()
        if (!forceRefresh) {
            playerCache[videoId]?.let { if (now < it.expiresAt) return it.value }
        } else {
            playerCache.remove(videoId)
        }
        val vd = fetchVisitorDataSync()

        // Try VISIONOS first (full ungated audio/mp4 & audio/webm streams with zero PO-token wall),
        // then fall back gracefully to ANDROID_VR and IOS if needed.
        var firstErr: IOException? = null
        for (profile in PlayerProfile.entries) {
            try {
                val parsed = requestPlayerWithProfile(videoId, vd, profile)
                playerCache[videoId] = CacheEntry(parsed, now + PLAYER_TTL_MS)
                return parsed
            } catch (e: IOException) {
                if (firstErr == null) firstErr = e
            }
        }
        throw firstErr ?: IOException("Failed to resolve YouTube audio stream")
    }

    @Throws(IOException::class)
    private fun requestPlayerWithProfile(videoId: String, vd: String, profile: PlayerProfile): ResolvedPlayer {
        val (ua, clientHeaderName, clientHeaderVer) = when (profile) {
            PlayerProfile.VISIONOS -> Triple(VISIONOS_UA, "101", VISIONOS_VERSION)
            PlayerProfile.ANDROID_VR -> Triple(VR_UA, "28", VR_VERSION)
            PlayerProfile.IOS -> Triple(IOS_UA, "5", IOS_VERSION)
        }
        val payload = buildJsonObject {
            putJsonObject("context") {
                putJsonObject("client") {
                    when (profile) {
                        PlayerProfile.VISIONOS -> {
                            put("clientName", "VISIONOS")
                            put("clientVersion", VISIONOS_VERSION)
                            put("deviceMake", "Apple")
                            put("deviceModel", "RealityDevice14,1")
                            put("osName", "visionOS")
                            put("osVersion", "1.3.21O771")
                        }
                        PlayerProfile.ANDROID_VR -> {
                            put("clientName", "ANDROID_VR")
                            put("clientVersion", VR_VERSION)
                            put("deviceMake", "Oculus")
                            put("deviceModel", "Quest 3")
                            put("androidSdkVersion", 32)
                            put("osName", "Android")
                            put("osVersion", "12L")
                        }
                        PlayerProfile.IOS -> {
                            put("clientName", "IOS")
                            put("clientVersion", IOS_VERSION)
                            put("deviceMake", "Apple")
                            put("deviceModel", "iPhone16,2")
                            put("osName", "iPhone")
                            put("osVersion", "18.3.2.22D82")
                        }
                    }
                    put("hl", "en")
                    put("gl", "US")
                    if (vd.isNotEmpty()) put("visitorData", vd)
                }
            }
            put("videoId", videoId)
            put("contentCheckOk", true)
            put("racyCheckOk", true)
        }.toString()

        val reqBuilder = Request.Builder()
            .url("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", ua)
            .header("X-YouTube-Client-Name", clientHeaderName)
            .header("X-YouTube-Client-Version", clientHeaderVer)
            .post(payload.toRequestBody(JSON_MEDIA))
        if (vd.isNotEmpty()) reqBuilder.header("X-Goog-Visitor-Id", vd)

        http.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IOException("YouTube player HTTP ${resp.code}")
            }
            val body = resp.body?.string() ?: throw IOException("Empty YouTube player body")
            val root = json.parseToJsonElement(body).jsonObject
            return parsePlayerResponse(root, videoId, userAgent = ua)
        }
    }

    suspend fun search(query: String): Result<SearchBundle> = withContext(Dispatchers.IO) {
        runCatching {
            val norm = query.trim().lowercase().replace(Regex("\\s+"), " ")
            if (norm.isEmpty()) return@runCatching SearchBundle()
            val now = System.currentTimeMillis()
            searchCache[norm]?.let { if (now < it.expiresAt) return@runCatching it.value }

            val vd = fetchVisitorDataSync()
            val payload = buildJsonObject {
                putJsonObject("context") {
                    putJsonObject("client") {
                        put("clientName", "WEB")
                        put("clientVersion", WEB_VERSION)
                        put("hl", "en")
                        put("gl", "US")
                        if (vd.isNotEmpty()) put("visitorData", vd)
                    }
                }
                put("query", query.trim())
            }.toString()

            val req = Request.Builder()
                .url("https://www.youtube.com/youtubei/v1/search")
                .header("User-Agent", WEB_UA)
                .header("X-YouTube-Client-Name", "1")
                .header("X-YouTube-Client-Version", WEB_VERSION)
                .post(payload.toRequestBody(JSON_MEDIA))
                .build()

            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) throw IOException("YouTube search HTTP ${resp.code}")
                val body = resp.body?.string() ?: throw IOException("Empty search body")
                val parsed = parseSearchResponse(json.parseToJsonElement(body).jsonObject)
                searchCache[norm] = CacheEntry(parsed, now + SEARCH_TTL_MS)
                parsed
            }
        }
    }

    suspend fun importPlaylist(urlOrId: String): Result<PlaylistImportResult> = withContext(Dispatchers.IO) {
        runCatching {
            val playlistId = extractPlaylistId(urlOrId)
                ?: throw IOException("Not a valid YouTube playlist URL or ID")
            val vd = fetchVisitorDataSync()
            val payload = buildJsonObject {
                putJsonObject("context") {
                    putJsonObject("client") {
                        put("clientName", "WEB")
                        put("clientVersion", WEB_VERSION)
                        put("hl", "en")
                        put("gl", "US")
                        if (vd.isNotEmpty()) put("visitorData", vd)
                    }
                }
                put("browseId", if (playlistId.startsWith("VL")) playlistId else "VL$playlistId")
            }.toString()

            val req = Request.Builder()
                .url("https://www.youtube.com/youtubei/v1/browse")
                .header("User-Agent", WEB_UA)
                .header("X-YouTube-Client-Name", "1")
                .header("X-YouTube-Client-Version", WEB_VERSION)
                .post(payload.toRequestBody(JSON_MEDIA))
                .build()

            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) throw IOException("YouTube playlist HTTP ${resp.code}")
                val body = resp.body?.string() ?: throw IOException("Empty playlist body")
                parsePlaylistBrowse(json.parseToJsonElement(body).jsonObject, playlistId)
            }
        }
    }

    /**
     * Direct offline `.m4a` downloader (chunked `&range=` fetches matching googlevideo's
     * unthrottled window — zero `yt-dlp` or `ffmpeg` needed).
     */
    suspend fun downloadAudio(
        track: Track,
        destDir: File,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val videoId = track.videoId ?: throw IOException("Track is not a YouTube stream")
            if (!destDir.exists()) destDir.mkdirs()

            val fmt = resolveStreamUrlBlocking(videoId, forceRefresh = false, preferMp4 = true)
            val dlHttp = clientForMediaUrl(http, fmt.url)
            val ext = if (fmt.isMp4) "m4a" else "webm"
            val baseName = sanitizeFilename("${track.displayArtist} - ${track.displayTitle}")
            val finalFile = File(destDir, "$baseName [$videoId].$ext")
            val tmpFile = File(destDir, "$baseName [$videoId].$ext.part")

            val total = fmt.contentLength ?: -1L
            val chunkSize = 1024L * 1024L // 1 MB chunks keep googlevideo fast & unthrottled
            var written = 0L

            FileOutputStream(tmpFile).use { fos ->
                if (total > 0) {
                    var offset = 0L
                    while (offset < total) {
                        val end = minOf(offset + chunkSize - 1, total - 1)
                        val rangedUrl = if (fmt.url.contains("?")) {
                            "${fmt.url}&range=$offset-$end"
                        } else {
                            "${fmt.url}?range=$offset-$end"
                        }
                        val req = Request.Builder()
                            .url(rangedUrl)
                            .header("User-Agent", fmt.userAgent)
                            .get()
                            .build()
                        dlHttp.newCall(req).execute().use { resp ->
                            if (!resp.isSuccessful) throw IOException("Download HTTP ${resp.code}")
                            val input = resp.body?.byteStream() ?: throw IOException("Empty chunk")
                            val buf = ByteArray(64 * 1024)
                            while (true) {
                                val n = input.read(buf)
                                if (n <= 0) break
                                fos.write(buf, 0, n)
                                written += n
                                onProgress((written.toFloat() / total.toFloat()).coerceIn(0f, 1f))
                            }
                        }
                        offset = end + 1
                    }
                } else {
                    val req = Request.Builder()
                        .url(fmt.url)
                        .header("User-Agent", fmt.userAgent)
                        .get()
                        .build()
                    dlHttp.newCall(req).execute().use { resp ->
                        if (!resp.isSuccessful) throw IOException("Download HTTP ${resp.code}")
                        val expected = resp.body?.contentLength() ?: -1L
                        val input = resp.body?.byteStream() ?: throw IOException("Empty stream")
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            fos.write(buf, 0, n)
                            written += n
                            if (expected > 0) {
                                onProgress((written.toFloat() / expected.toFloat()).coerceIn(0f, 1f))
                            }
                        }
                    }
                }
                fos.flush()
            }

            if (written <= 0L) {
                tmpFile.delete()
                throw IOException("Downloaded empty audio file")
            }
            if (finalFile.exists()) finalFile.delete()
            if (!tmpFile.renameTo(finalFile)) {
                tmpFile.copyTo(finalFile, overwrite = true)
                tmpFile.delete()
            }
            onProgress(1f)
            finalFile
        }
    }
}
