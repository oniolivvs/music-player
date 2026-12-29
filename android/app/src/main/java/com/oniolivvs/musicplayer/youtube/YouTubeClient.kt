package com.oniolivvs.musicplayer.youtube

import com.oniolivvs.musicplayer.model.AndroidReleaseInfo
import com.oniolivvs.musicplayer.model.LyricLine
import com.oniolivvs.musicplayer.model.PlaylistHit
import com.oniolivvs.musicplayer.model.PlaylistImportResult
import com.oniolivvs.musicplayer.model.SearchBundle
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.YouTubeFeedSection
import com.oniolivvs.musicplayer.model.isValidVideoId
import com.oniolivvs.musicplayer.model.sanitizeFilename
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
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
            .dns(PreferIpv4Dns)
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(15, TimeUnit.SECONDS)
            .writeTimeout(10, TimeUnit.SECONDS)
            .callTimeout(25, TimeUnit.SECONDS)
            .retryOnConnectionFailure(true)
            .build()

        /**
         * Prefers IPv4 when DNS returns both A and AAAA records (prevents YouTube's
         * aggressive IPv6 403 / 0-byte throttling & dual-stack stalls on mobile/Wi-Fi),
         * while falling back seamlessly to IPv6 on IPv6-only NAT64 carriers.
         */
        internal fun orderPreferIpv4(all: List<InetAddress>): List<InetAddress> {
            val v4 = all.filterIsInstance<Inet4Address>()
            return if (v4.isNotEmpty()) v4 else all
        }

        private object PreferIpv4Dns : Dns {
            override fun lookup(hostname: String): List<InetAddress> =
                orderPreferIpv4(Dns.SYSTEM.lookup(hostname))
        }

        fun isBotCheckError(msg: String): Boolean {
            val m = msg.lowercase()
            return m.contains("confirm you're not a bot") ||
                m.contains("confirm you\u2019re not a bot") ||
                m.contains("login_required")
        }

        fun isRateLimitError(msg: String): Boolean {
            if (isBotCheckError(msg)) return true
            val m = msg.lowercase()
            return m.contains("http 429") ||
                m.contains("status 429") ||
                m.contains("too many requests") ||
                m.contains("rate limit") ||
                m.contains("rate-limit") ||
                m.contains("quota exceeded") ||
                m.contains("http 503") ||
                m.contains("service unavailable")
        }

        fun parseRetryAfterSecs(header: String?): Long? {
            val v = header?.trim()?.toLongOrNull() ?: return null
            return v.coerceIn(1L, 120L)
        }

        /** Compare unified (`v0.24.8`) or legacy (`android-v0.24.7-test.3`) release tags against installed versionName. */
        fun isRemoteVersionNewer(remoteTag: String, currentVersionName: String): Boolean {
            fun clean(v: String): String =
                v.trim().removePrefix("android-").removePrefix("v").removePrefix("V")
            fun semver(v: String): Triple<Int, Int, Int> {
                val base = clean(v).substringBefore('-')
                val parts = base.split('.')
                return Triple(
                    parts.getOrNull(0)?.toIntOrNull() ?: 0,
                    parts.getOrNull(1)?.toIntOrNull() ?: 0,
                    parts.getOrNull(2)?.toIntOrNull() ?: 0,
                )
            }
            val rClean = clean(remoteTag)
            val cClean = clean(currentVersionName)
            if (rClean.equals(cClean, ignoreCase = true)) return false
            val r = semver(rClean)
            val c = semver(cClean)
            if (r.first != c.first) return r.first > c.first
            if (r.second != c.second) return r.second > c.second
            if (r.third != c.third) return r.third > c.third
            val rPre = rClean.contains('-')
            val cPre = cClean.contains('-')
            if (!rPre && cPre) return true
            if (rPre && !cPre) return false
            val rTail = Regex("(\\d+)$").find(rClean)?.groupValues?.getOrNull(1)?.toIntOrNull() ?: 0
            val cTail = Regex("(\\d+)$").find(cClean)?.groupValues?.getOrNull(1)?.toIntOrNull() ?: 0
            return rTail > cTail
        }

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
        private val SW_VISITOR_REGEX = Pattern.compile("\"(Cg[a-zA-Z0-9_%-]{10,600})\"")
        private val HLS_URI_ATTR_REGEX = Pattern.compile("URI=\"([^\"]+)\"")
        private val YT_VIDEO_URL_REGEX =
            Pattern.compile("(?:v=|youtu\\.be/|shorts/|embed/)([A-Za-z0-9_-]{11})")
        private val YT_PLAYLIST_URL_REGEX =
            Pattern.compile("[?&]list=([A-Za-z0-9_-]{12,64})")

        /** Extracts the 11-char video ID from either `ytstream://video/<id>` or legacy `ytstream://<id>`. */
        fun extractVideoIdFromStreamUri(uriString: String): String? {
            val cleaned = uriString.removePrefix("ytstream://").trimStart('/')
            val candidate = when {
                cleaned.startsWith("video/") -> cleaned.removePrefix("video/").substringBefore('/').substringBefore('?')
                else -> cleaned.substringBefore('/').substringBefore('?')
            }
            return candidate.takeIf { isValidVideoId(it) }
        }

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
        internal fun parsePlayerResponse(json: JsonObject, videoId: String, userAgent: String = VISIONOS_UA): ResolvedPlayer {
            val statusObj = json["playabilityStatus"]?.jsonObject
            val status = statusObj?.get("status")?.jsonPrimitive?.contentOrNull.orEmpty()
            if (status.isNotEmpty() && status != "OK") {
                val reason = statusObj?.get("reason")?.jsonPrimitive?.contentOrNull
                    ?: "Stream unavailable ($status)"
                throw IOException(reason)
            }
            val streaming = json["streamingData"]?.jsonObject
                ?: throw IOException("No streamingData returned")
            val adaptive = streaming["adaptiveFormats"]?.jsonArray
            val progressive = streaming["formats"]?.jsonArray
            val hlsManifest = streaming["hlsManifestUrl"]?.jsonPrimitive?.contentOrNull
                ?.takeIf { it.startsWith("https://") }

            val audioFormats = adaptive.orEmpty().mapNotNull { el ->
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

            // Fallback to progressive muxed mp4 (e.g. itag=18) only if adaptive audio is empty
            val fallbackFormats = if (audioFormats.isEmpty()) {
                progressive.orEmpty().mapNotNull { el ->
                    val obj = el.jsonObject
                    val mime = obj["mimeType"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val url = obj["url"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                    val bitrate = obj["bitrate"]?.jsonPrimitive?.longOrNull ?: 0L
                    val contentLen = obj["contentLength"]?.jsonPrimitive?.contentOrNull?.toLongOrNull()
                        ?: obj["contentLength"]?.jsonPrimitive?.longOrNull
                    AudioFormat(
                        url = url,
                        mimeType = mime,
                        bitrate = bitrate,
                        contentLength = contentLen,
                        isMp4 = mime.contains("mp4"),
                        userAgent = userAgent,
                    )
                }
            } else {
                emptyList()
            }

            val formats = (audioFormats + fallbackFormats)
            if (formats.isEmpty() && hlsManifest == null) {
                throw IOException("No direct audio stream found")
            }

            val details = json["videoDetails"]?.jsonObject
            val title = details?.get("title")?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                .ifEmpty { videoId }
            val author = details?.get("author")?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
            val dur = details?.get("lengthSeconds")?.jsonPrimitive?.contentOrNull?.toLongOrNull() ?: 0L
            val captionTracks = json["captions"]?.jsonObject
                ?.get("playerCaptionsTracklistRenderer")?.jsonObject
                ?.get("captionTracks")?.jsonArray.orEmpty()
                .mapNotNull { el ->
                    val obj = el.jsonObject
                    val baseUrl = obj["baseUrl"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                    val lang = obj["languageCode"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val isAuto = obj["kind"]?.jsonPrimitive?.contentOrNull == "asr"
                    CaptionTrack(baseUrl = baseUrl, languageCode = lang, isAutoGenerated = isAuto)
                }
            return ResolvedPlayer(
                videoId = videoId,
                title = title,
                artist = author,
                durationSecs = dur,
                formats = formats.sortedBy { it.bitrate },
                hlsManifestUrl = hlsManifest,
                captions = captionTracks,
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

        /** Orders candidate formats for resilient playback fallback: best MP4 -> best Opus/WebM -> lower MP4. */
        internal fun orderedFormatsForPlayback(player: ResolvedPlayer): List<AudioFormat> {
            val mp4s = player.formats.filter { it.isMp4 }.sortedByDescending { it.bitrate }
            val others = player.formats.filterNot { it.isMp4 }.sortedByDescending { it.bitrate }
            val ordered = mutableListOf<AudioFormat>()
            mp4s.firstOrNull()?.let { ordered.add(it) }
            others.firstOrNull()?.let { ordered.add(it) }
            mp4s.drop(1).forEach { ordered.add(it) }
            others.drop(1).forEach { ordered.add(it) }
            return ordered
        }

        /** Extracts the highest-quality audio-only HLS playlist URI from a YouTube master m3u8 manifest. */
        internal fun extractBestHlsAudioPlaylist(masterM3u8: String): String? {
            val uris = mutableListOf<String>()
            for (line in masterM3u8.lineSequence()) {
                val trimmed = line.trim()
                if (!trimmed.startsWith("#EXT-X-MEDIA:") || !trimmed.contains("TYPE=AUDIO")) continue
                val m = HLS_URI_ATTR_REGEX.matcher(trimmed)
                if (m.find()) {
                    m.group(1)?.takeIf { it.startsWith("https://") }?.let { uris.add(it) }
                }
            }
            // YouTube lists itag=233 (low) before itag=234 (high 128k AAC)
            return uris.lastOrNull()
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

    data class CaptionTrack(
        val baseUrl: String,
        val languageCode: String,
        val isAutoGenerated: Boolean = false,
    )

    data class ResolvedPlayer(
        val videoId: String,
        val title: String,
        val artist: String,
        val durationSecs: Long,
        val formats: List<AudioFormat>,
        val hlsManifestUrl: String? = null,
        val captions: List<CaptionTrack> = emptyList(),
    )

    private data class CacheEntry<T>(val value: T, val expiresAt: Long)

    /**
     * Coalescing AIMD anti-429 governor mirroring desktop `yt_governor.rs`:
     * spaces player API requests with randomized jitter and coalesces concurrent
     * rate-limit signals arriving inside an active cooldown window so batch
     * downloads never snowball backoff or collapse unnecessarily.
     */
    class AntiRateLimitGovernor(
        private val nominalGapMs: Long = 320L,
        private val maxGapMs: Long = 8_000L,
        private val jitterRangeMs: Long = 180L,
        private val baseCooldownMs: Long = 3_500L,
        private val maxCooldownMs: Long = 45_000L,
        private val recoverAfter: Int = 4,
    ) {
        private var currentGapMs: Long = nominalGapMs
        private var nextSlotMs: Long = 0L
        private var cooldownUntilMs: Long = 0L
        private var rlStreak: Int = 0
        private var okStreak: Int = 0

        @Synchronized
        fun remainingCooldownMs(nowMs: Long = System.currentTimeMillis()): Long =
            (cooldownUntilMs - nowMs).coerceAtLeast(0L)

        @Synchronized
        fun reserveWaitMs(nowMs: Long = System.currentTimeMillis()): Long {
            val ready = maxOf(nextSlotMs, cooldownUntilMs)
            val start = maxOf(nowMs, ready)
            val jit = if (jitterRangeMs > 0) (Math.random() * jitterRangeMs).toLong() else 0L
            nextSlotMs = start + currentGapMs + jit
            return (start - nowMs).coerceAtLeast(0L)
        }

        fun waitSlotBlocking() {
            val waitMs = reserveWaitMs()
            if (waitMs > 0L) {
                try {
                    Thread.sleep(waitMs)
                } catch (_: InterruptedException) {
                    Thread.currentThread().interrupt()
                }
            }
        }

        @Synchronized
        fun recordSuccess() {
            okStreak += 1
            if (okStreak >= recoverAfter) {
                okStreak = 0
                rlStreak = (rlStreak - 1).coerceAtLeast(0)
                if (currentGapMs > nominalGapMs) {
                    val decayed = (currentGapMs * 4L) / 5L
                    currentGapMs = if (decayed <= nominalGapMs + 15L) nominalGapMs else decayed
                }
            }
        }

        /** Returns `(waitMs, escalated)`. Coalesces hits arriving during an active cooldown. */
        @Synchronized
        fun recordRateLimit(
            retryAfterSecs: Long? = null,
            nowMs: Long = System.currentTimeMillis(),
        ): Pair<Long, Boolean> {
            okStreak = 0
            val headerMs = (retryAfterSecs ?: 0L) * 1000L
            val activeRem = (cooldownUntilMs - nowMs).coerceAtLeast(0L)
            if (activeRem > 0L) {
                if (headerMs > activeRem) {
                    val waitMs = headerMs.coerceAtMost(maxCooldownMs) + (Math.random() * 400).toLong()
                    cooldownUntilMs = nowMs + waitMs
                    return waitMs to false
                }
                return activeRem to false
            }
            rlStreak = (rlStreak + 1).coerceAtMost(8)
            val exp = 1L shl (rlStreak - 1).coerceAtMost(4)
            val computed = (baseCooldownMs * exp).coerceAtMost(maxCooldownMs)
            val waitMs = maxOf(computed, headerMs).coerceAtMost(maxCooldownMs) + (Math.random() * 500).toLong()
            cooldownUntilMs = nowMs + waitMs
            currentGapMs = (maxOf(currentGapMs, nominalGapMs) * 2L).coerceAtMost(maxGapMs)
            return waitMs to true
        }

        @Synchronized
        fun currentStreak(): Int = rlStreak
    }

    val governor = AntiRateLimitGovernor()

    private val json = Json { ignoreUnknownKeys = true; isLenient = true }
    private val searchCache = ConcurrentHashMap<String, CacheEntry<SearchBundle>>()
    private val playerCache = ConcurrentHashMap<String, CacheEntry<ResolvedPlayer>>()

    @Volatile
    private var cachedVisitor: CacheEntry<String>? = null

    fun invalidateVisitorData() {
        cachedVisitor = null
    }

    private fun fetchVisitorDataSync(forceRefresh: Boolean = false): String {
        val now = System.currentTimeMillis()
        if (!forceRefresh) {
            cachedVisitor?.let { if (now < it.expiresAt) return it.value }
        }

        // Tier 1 (fastest, ~1 KB JSON): Innertube /youtubei/v1/visitor_id (never hits EU/mobile HTML redirects)
        try {
            val payload = buildJsonObject {
                putJsonObject("context") {
                    putJsonObject("client") {
                        put("clientName", "VISIONOS")
                        put("clientVersion", VISIONOS_VERSION)
                        put("deviceMake", "Apple")
                        put("deviceModel", "RealityDevice14,1")
                        put("osName", "visionOS")
                        put("osVersion", "1.3.21O771")
                        put("hl", "en")
                    }
                }
            }.toString()
            val req = Request.Builder()
                .url("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
                .header("User-Agent", VISIONOS_UA)
                .header("X-YouTube-Client-Name", "101")
                .header("X-YouTube-Client-Version", VISIONOS_VERSION)
                .post(payload.toRequestBody(JSON_MEDIA))
                .build()
            http.newCall(req).execute().use { resp ->
                if (resp.isSuccessful) {
                    val body = resp.body?.string().orEmpty()
                    val vd = json.parseToJsonElement(body).jsonObject["responseContext"]
                        ?.jsonObject?.get("visitorData")?.jsonPrimitive?.contentOrNull.orEmpty()
                    if (vd.length >= 10) {
                        cachedVisitor = CacheEntry(vd, now + VISITOR_TTL_MS)
                        return vd
                    }
                }
            }
        } catch (_: Exception) {
        }

        // Tier 2: compact sw.js_data endpoint
        try {
            val req = Request.Builder()
                .url("https://www.youtube.com/sw.js_data")
                .header("User-Agent", WEB_UA)
                .header("Accept-Language", "en")
                .header("Cookie", "SOCS=CAI")
                .get()
                .build()
            http.newCall(req).execute().use { resp ->
                if (resp.isSuccessful) {
                    val body = resp.body?.string().orEmpty()
                    val m = SW_VISITOR_REGEX.matcher(body)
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

        // Tier 3: desktop homepage with SOCS=CAI cookie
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

    /** Blocking resolution returning the single best audio format (used by offline downloader). */
    @Throws(IOException::class)
    fun resolveStreamUrlBlocking(videoId: String, forceRefresh: Boolean = false, preferMp4: Boolean = true): AudioFormat {
        val player = fetchPlayerBlocking(videoId, forceRefresh)
        if (player.formats.isEmpty()) throw IOException("No direct audio stream found")
        return pickBestFormat(player, preferMp4 = preferMp4)
    }

    /**
     * Resolves an ordered list of direct audio format candidates for [YouTubeDataSource].
     * When [profileIndex] == 0, uses VISIONOS (primary ungated client); higher indices try
     * fresh visitorData + fallback clients (`ANDROID_VR`, `IOS`) so a 403 or 0-byte chunk on
     * one client/format automatically falls through without looping on the same failing URL.
     */
    @Throws(IOException::class)
    fun resolveFormatsForAttemptBlocking(videoId: String, attempt: Int): List<AudioFormat> {
        val now = System.currentTimeMillis()
        when (attempt) {
            0 -> {
                val cached = playerCache[videoId]?.takeIf { now < it.expiresAt && it.value.formats.isNotEmpty() }?.value
                val player = cached ?: fetchProfileWithFreshVisitorRetry(videoId, PlayerProfile.VISIONOS)
                if (player.formats.isEmpty()) throw IOException("No direct audio stream found")
                playerCache[videoId] = CacheEntry(player, now + PLAYER_TTL_MS)
                return orderedFormatsForPlayback(player)
            }
            1 -> {
                // Force-refresh both visitorData & VISIONOS player in case URL/visitor expired or IP changed
                playerCache.remove(videoId)
                invalidateVisitorData()
                val player = requestPlayerWithProfile(videoId, fetchVisitorDataSync(forceRefresh = true), PlayerProfile.VISIONOS)
                if (player.formats.isEmpty()) throw IOException("No direct audio stream found")
                playerCache[videoId] = CacheEntry(player, now + PLAYER_TTL_MS)
                return orderedFormatsForPlayback(player)
            }
            2 -> {
                val vd = fetchVisitorDataSync(forceRefresh = false)
                val player = requestPlayerWithProfile(videoId, vd, PlayerProfile.ANDROID_VR)
                if (player.formats.isEmpty()) throw IOException("No ANDROID_VR audio stream")
                return orderedFormatsForPlayback(player)
            }
            else -> {
                val vd = fetchVisitorDataSync(forceRefresh = false)
                val player = requestPlayerWithProfile(videoId, vd, PlayerProfile.IOS)
                if (player.formats.isEmpty()) throw IOException("No IOS audio stream")
                return orderedFormatsForPlayback(player)
            }
        }
    }

    /**
     * Resolves a playable HLS audio manifest URL (via VISIONOS `hlsManifestUrl`) as a
     * last-resort fallback for Media3 `HlsMediaSource` when direct progressive chunks fail.
     */
    fun resolveHlsAudioUrlBlocking(videoId: String): Pair<String, String>? {
        return runCatching {
            val now = System.currentTimeMillis()
            val cached = playerCache[videoId]?.takeIf { now < it.expiresAt && it.value.hlsManifestUrl != null }?.value
            val player = cached ?: fetchProfileWithFreshVisitorRetry(videoId, PlayerProfile.VISIONOS)
            val masterUrl = player.hlsManifestUrl ?: return null
            val pinned = clientForMediaUrl(http, masterUrl)
            val req = Request.Builder()
                .url(masterUrl)
                .header("User-Agent", VISIONOS_UA)
                .get()
                .build()
            val audioPlaylist = pinned.newCall(req).execute().use { resp ->
                if (resp.isSuccessful) {
                    val m3u = resp.body?.string().orEmpty()
                    extractBestHlsAudioPlaylist(m3u)
                } else null
            }
            (audioPlaylist ?: masterUrl) to VISIONOS_UA
        }.getOrNull()
    }

    private enum class PlayerProfile { VISIONOS, ANDROID_VR, IOS }

    @Throws(IOException::class)
    private fun fetchProfileWithFreshVisitorRetry(videoId: String, profile: PlayerProfile): ResolvedPlayer {
        val vd = fetchVisitorDataSync(forceRefresh = false)
        return try {
            requestPlayerWithProfile(videoId, vd, profile)
        } catch (e: IOException) {
            // If visitorData was stale or empty, refresh it once and retry this profile immediately
            val freshVd = fetchVisitorDataSync(forceRefresh = true)
            if (freshVd.isNotEmpty() && freshVd != vd) {
                requestPlayerWithProfile(videoId, freshVd, profile)
            } else {
                throw e
            }
        }
    }

    @Throws(IOException::class)
    fun fetchPlayerBlocking(videoId: String, forceRefresh: Boolean = false): ResolvedPlayer {
        val now = System.currentTimeMillis()
        if (!forceRefresh) {
            playerCache[videoId]?.let { if (now < it.expiresAt) return it.value }
        } else {
            playerCache.remove(videoId)
            invalidateVisitorData()
        }

        // Try VISIONOS first (full ungated audio/mp4 & audio/webm streams with zero PO-token wall),
        // then fall back gracefully to ANDROID_VR and IOS with automatic visitorData rotation
        // before recording a global anti-429 cooldown.
        var firstErr: IOException? = null
        var rotatedVisitor = false
        var allBotChecked = true
        for (profile in PlayerProfile.entries) {
            try {
                val parsed = if (profile == PlayerProfile.VISIONOS) {
                    fetchProfileWithFreshVisitorRetry(videoId, profile)
                } else {
                    requestPlayerWithProfile(videoId, fetchVisitorDataSync(forceRefresh = false), profile)
                }
                governor.recordSuccess()
                playerCache[videoId] = CacheEntry(parsed, now + PLAYER_TTL_MS)
                return parsed
            } catch (e: IOException) {
                val msg = e.message.orEmpty()
                if (firstErr == null) firstErr = e
                if (isBotCheckError(msg)) {
                    if (!rotatedVisitor) {
                        rotatedVisitor = true
                        invalidateVisitorData()
                    }
                    try { Thread.sleep(250L) } catch (_: InterruptedException) {}
                    continue
                }
                allBotChecked = false
                if (isRateLimitError(msg)) {
                    throw e
                }
            }
        }
        val err = firstErr ?: IOException("Failed to resolve YouTube audio stream")
        if (allBotChecked && isBotCheckError(err.message.orEmpty())) {
            governor.recordRateLimit()
        }
        throw err
    }

    @Throws(IOException::class)
    private fun requestPlayerWithProfile(videoId: String, vd: String, profile: PlayerProfile): ResolvedPlayer {
        governor.waitSlotBlocking()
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
            if (resp.code == 429 || resp.code == 503) {
                val ra = parseRetryAfterSecs(resp.header("Retry-After"))
                governor.recordRateLimit(retryAfterSecs = ra)
                throw IOException("YouTube player HTTP ${resp.code} Too Many Requests")
            }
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
     * Fetches YouTube's home/discovery feed (Recommended based on recent plays + Trending Music),
     * matching Windows `reload_yt_feed()`.
     */
    suspend fun fetchHomeFeed(seedQueries: List<String>): Result<List<YouTubeFeedSection>> = withContext(Dispatchers.IO) {
        runCatching {
            val sections = mutableListOf<YouTubeFeedSection>()
            val seen = HashSet<String>()

            if (seedQueries.isNotEmpty()) {
                val recTracks = mutableListOf<Track>()
                for (seed in seedQueries.take(2)) {
                    val found = search("$seed music").getOrNull()?.videos.orEmpty()
                    for (t in found) {
                        if (seen.add(t.path)) recTracks.add(t)
                        if (recTracks.size >= 12) break
                    }
                    if (recTracks.size >= 12) break
                }
                if (recTracks.isNotEmpty()) {
                    sections.add(
                        YouTubeFeedSection(
                            title = "Recommended for you",
                            subtitle = "Based on your recent plays",
                            tracks = recTracks,
                        )
                    )
                }
            }

            val trending = search("official music video trending 2026").getOrNull()?.videos
                .orEmpty()
                .filter { seen.add(it.path) }
                .take(12)
            if (trending.isNotEmpty()) {
                sections.add(
                    YouTubeFeedSection(
                        title = "Trending Music",
                        subtitle = "Popular streams right now",
                        tracks = trending,
                    )
                )
            }
            sections
        }
    }

    /**
     * Fetches timed YouTube captions (`fmt=json3`) as a fallback synced lyrics provider
     * matching Windows `lyrics_youtube_captions`.
     */
    suspend fun fetchYouTubeCaptions(videoId: String, preferredLang: String = "auto"): List<LyricLine> =
        withContext(Dispatchers.IO) {
            runCatching {
                val player = fetchPlayerBlocking(videoId, forceRefresh = false)
                if (player.captions.isEmpty()) return@runCatching emptyList()
                val manual = player.captions.filterNot { it.isAutoGenerated }
                val pool = manual.ifEmpty { player.captions }
                val picked = if (preferredLang != "auto" && preferredLang.isNotBlank()) {
                    pool.firstOrNull { it.languageCode.startsWith(preferredLang, ignoreCase = true) } ?: pool.first()
                } else {
                    pool.first()
                }
                val url = if (picked.baseUrl.contains("fmt=")) {
                    picked.baseUrl
                } else {
                    val sep = if (picked.baseUrl.contains('?')) '&' else '?'
                    "${picked.baseUrl}${sep}fmt=json3"
                }
                val req = Request.Builder()
                    .url(url)
                    .header("User-Agent", VISIONOS_UA)
                    .get()
                    .build()
                http.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) return@runCatching emptyList()
                    val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                    val events = root["events"]?.jsonArray.orEmpty()
                    val lines = mutableListOf<LyricLine>()
                    for (ev in events) {
                        val obj = ev.jsonObject
                        val startMs = obj["tStartMs"]?.jsonPrimitive?.longOrNull ?: continue
                        val segs = obj["segs"]?.jsonArray ?: continue
                        val text = segs.mapNotNull { it.jsonObject["utf8"]?.jsonPrimitive?.contentOrNull }
                            .joinToString("")
                            .replace("\n", " ")
                            .trim()
                        if (text.isNotEmpty() && text != "♪") {
                            lines.add(LyricLine(timeMs = startMs, text = text))
                        }
                    }
                    lines.sortedBy { it.timeMs }
                }
            }.getOrDefault(emptyList())
        }

    /** Checks GitHub Releases for the latest unified or Android-tagged APK release. */
    suspend fun checkAndroidUpdate(currentVersionName: String): Result<AndroidReleaseInfo?> =
        withContext(Dispatchers.IO) {
            runCatching {
                val req = Request.Builder()
                    .url("https://api.github.com/repos/oniolivvs/music-player/releases?per_page=15")
                    .header("Accept", "application/vnd.github+json")
                    .header("User-Agent", "MusicPlayerAndroid/$currentVersionName")
                    .get()
                    .build()
                http.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) throw IOException("GitHub API HTTP ${resp.code}")
                    val arr = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonArray
                    for (el in arr) {
                        val obj = el.jsonObject
                        if (obj["draft"]?.jsonPrimitive?.booleanOrNull == true) continue
                        val tag = obj["tag_name"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val assets = obj["assets"]?.jsonArray.orEmpty()
                        val apkAsset = assets.firstOrNull {
                            it.jsonObject["name"]?.jsonPrimitive?.contentOrNull?.endsWith(".apk", ignoreCase = true) == true
                        }?.jsonObject ?: continue
                        val apkUrl = apkAsset["browser_download_url"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val apkSize = apkAsset["size"]?.jsonPrimitive?.longOrNull ?: 0L
                        val name = obj["name"]?.jsonPrimitive?.contentOrNull.orEmpty().ifBlank { tag }
                        val htmlUrl = obj["html_url"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val isNewer = isRemoteVersionNewer(tag, currentVersionName)
                        return@runCatching AndroidReleaseInfo(
                            tag = tag,
                            name = name,
                            url = htmlUrl,
                            apkUrl = apkUrl,
                            apkSize = apkSize,
                            isNewer = isNewer,
                        )
                    }
                    null
                }
            }
        }

    /**
     * Direct offline `.m4a` downloader (chunked `&range=` fetches matching googlevideo's
     * unthrottled window — zero `yt-dlp` or `ffmpeg` needed) with transparent anti-429
     * cooldown recovery, per-chunk retry, and expired-URL re-resolution.
     */
    suspend fun downloadAudio(
        track: Track,
        destDir: File,
        qualitySetting: String = "best",
        onStatus: ((String) -> Unit)? = null,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val videoId = track.videoId ?: throw IOException("Track is not a YouTube stream")
            if (!destDir.exists()) destDir.mkdirs()

            val maxKbps = qualitySetting.toIntOrNull()
            var lastError: IOException? = null

            for (round in 0 until 3) {
                if (round > 0) {
                    val waitMs = governor.remainingCooldownMs()
                        .coerceAtLeast(2_500L + (Math.random() * 1_500).toLong())
                        .coerceAtMost(35_000L)
                    val waitSec = ((waitMs + 999L) / 1000L).coerceAtLeast(1L)
                    onStatus?.invoke("Anti-429 · retrying in ${waitSec}s…")
                    kotlinx.coroutines.delay(waitMs)
                    invalidateVisitorData()
                    invalidatePlayer(videoId)
                    onStatus?.invoke("Connecting…")
                }

                try {
                    val player = fetchPlayerBlocking(videoId, forceRefresh = round > 0)
                    if (player.formats.isEmpty()) throw IOException("No direct audio stream found")
                    var fmt = pickBestFormat(player, preferMp4 = true, maxKbps = maxKbps)
                    var dlHttp = clientForMediaUrl(http, fmt.url)
                    val ext = if (fmt.isMp4) "m4a" else "webm"
                    val baseName = sanitizeFilename("${track.displayArtist} - ${track.displayTitle}")
                    val finalFile = File(destDir, "$baseName [$videoId].$ext")
                    val tmpFile = File(destDir, "$baseName [$videoId].$ext.part")

                    val total = fmt.contentLength ?: -1L
                    val chunkSize = 1024L * 1024L // 1 MB chunks keep googlevideo fast & unthrottled
                    var written = 0L

                    try {
                        FileOutputStream(tmpFile).use { fos ->
                            if (total > 0) {
                                var offset = 0L
                                while (offset < total) {
                                    val end = minOf(offset + chunkSize - 1, total - 1)
                                    var chunkDone = false
                                    var chunkErr: IOException? = null
                                    for (attempt in 0 until 3) {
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
                                        try {
                                            dlHttp.newCall(req).execute().use { resp ->
                                                if (resp.code == 429 || resp.code == 503) {
                                                    val ra = parseRetryAfterSecs(resp.header("Retry-After"))
                                                    val (cdMs, _) = governor.recordRateLimit(retryAfterSecs = ra)
                                                    chunkErr = IOException("Download HTTP ${resp.code} Too Many Requests")
                                                    if (cdMs <= 20_000L && attempt < 2) {
                                                        onStatus?.invoke("Anti-429 · pausing ${(cdMs / 1000L).coerceAtLeast(1L)}s…")
                                                        kotlinx.coroutines.delay(cdMs)
                                                    } else {
                                                        throw chunkErr!!
                                                    }
                                                } else if ((resp.code == 403 || resp.code == 410) && attempt < 2) {
                                                    val fresh = fetchPlayerBlocking(videoId, forceRefresh = true)
                                                    fmt = pickBestFormat(fresh, preferMp4 = true, maxKbps = maxKbps)
                                                    dlHttp = clientForMediaUrl(http, fmt.url)
                                                    chunkErr = IOException("Download HTTP ${resp.code} (refreshed URL)")
                                                } else if (!resp.isSuccessful) {
                                                    throw IOException("Download HTTP ${resp.code}")
                                                } else {
                                                    val input = resp.body?.byteStream() ?: throw IOException("Empty chunk")
                                                    val buf = ByteArray(64 * 1024)
                                                    var chunkBytes = 0L
                                                    while (true) {
                                                        val n = input.read(buf)
                                                        if (n <= 0) break
                                                        fos.write(buf, 0, n)
                                                        written += n
                                                        chunkBytes += n
                                                        onProgress((written.toFloat() / total.toFloat()).coerceIn(0f, 1f))
                                                    }
                                                    if (chunkBytes <= 0L) throw IOException("0-byte CDN chunk")
                                                    governor.recordSuccess()
                                                    chunkDone = true
                                                }
                                            }
                                        } catch (ioe: IOException) {
                                            chunkErr = ioe
                                            if (isRateLimitError(ioe.message.orEmpty())) throw ioe
                                            if (attempt < 2) kotlinx.coroutines.delay(300L * (attempt + 1))
                                        }
                                        if (chunkDone) break
                                    }
                                    if (!chunkDone) throw chunkErr ?: IOException("Chunk transfer failed")
                                    offset = end + 1
                                }
                            } else {
                                val req = Request.Builder()
                                    .url(fmt.url)
                                    .header("User-Agent", fmt.userAgent)
                                    .get()
                                    .build()
                                dlHttp.newCall(req).execute().use { resp ->
                                    if (resp.code == 429 || resp.code == 503) {
                                        val ra = parseRetryAfterSecs(resp.header("Retry-After"))
                                        governor.recordRateLimit(retryAfterSecs = ra)
                                        throw IOException("Download HTTP ${resp.code} Too Many Requests")
                                    }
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
                    } catch (e: IOException) {
                        tmpFile.delete()
                        throw e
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
                    return@runCatching finalFile
                } catch (e: IOException) {
                    lastError = e
                    val retryable = isRateLimitError(e.message.orEmpty()) ||
                        e.message.orEmpty().contains("HTTP 403", ignoreCase = true) ||
                        e.message.orEmpty().contains("0-byte", ignoreCase = true)
                    if (!retryable || round >= 2) throw e
                }
            }
            throw lastError ?: IOException("Download failed")
        }
    }
}
