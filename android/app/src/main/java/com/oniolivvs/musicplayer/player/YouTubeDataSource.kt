package com.oniolivvs.musicplayer.player

import android.net.Uri
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.IOException
import java.io.InputStream
import kotlin.math.min

/**
 * Custom Media3 `DataSource` for `ytstream://video/<videoId>` (and legacy `ytstream://<videoId>`).
 *
 * Designed for rock-solid real-device mobile playback:
 * 1. Translates ExoPlayer seeks & sequential reads into unthrottled 1.5 MB `&range=` chunks
 *    (with automatic fallback to HTTP `Range:` headers if `&range=` is rejected).
 * 2. Pins DNS address family (IPv4 vs IPv6) to match the URL's `ip=` param.
 * 3. Pre-validates the first byte of every candidate before committing — immediately rejecting
 *    HTTP 403/410, HTML consent pages, and 0-byte HTTP 200 responses, then falling through
 *    across formats (MP4 -> Opus/WebM), fresh visitorData, and fallback Innertube clients.
 * 4. Guarantees bounded reads with zero possibility of infinite buffering loops on empty chunks.
 */
@OptIn(UnstableApi::class)
class YouTubeDataSource(
    private val baseHttp: OkHttpClient,
    private val ytClient: YouTubeClient,
    private val fallbackFactory: DataSource.Factory,
) : BaseDataSource(/* isNetwork = */ true) {

    companion object {
        private const val TAG = "YouTubeDataSource"
        private const val CHUNK_BYTES = 1536L * 1024L // 1.5 MB unthrottled googlevideo chunk
        private const val PROBE_BUF_BYTES = 8 * 1024
        private val CONTENT_RANGE_TOTAL = Regex("""bytes\s+\d+-\d+/(\d+)""", RegexOption.IGNORE_CASE)

        internal fun parseTotalFromContentRange(header: String?): Long? {
            if (header.isNullOrBlank()) return null
            val m = CONTENT_RANGE_TOTAL.find(header) ?: return null
            return m.groupValues[1].toLongOrNull()
        }

        internal fun parseClen(url: String): Long? {
            val q = url.substringAfter('?', "")
            for (kv in q.split('&')) {
                if (kv.startsWith("clen=")) {
                    return kv.removePrefix("clen=").toLongOrNull()
                }
            }
            return null
        }
    }

    private enum class RangeMode { QUERY_PARAM, HTTP_HEADER }

    private var delegate: DataSource? = null
    private var currentUri: Uri? = null
    private var videoId: String = ""
    private var mediaUrl: String = ""
    private var userAgent: String = YouTubeClient.VISIONOS_UA
    private var rangeMode: RangeMode = RangeMode.QUERY_PARAM
    private var pinnedHttp: OkHttpClient = baseHttp
    private var totalLength: Long = C.LENGTH_UNSET.toLong()
    private var readPos: Long = 0L
    private var remainingRequested: Long = C.LENGTH_UNSET.toLong()
    private var activeResponse: Response? = null
    private var activeStream: InputStream? = null
    private var bytesReadInChunk: Long = 0L
    private var prefetched: ByteArray? = null
    private var prefetchedOffset: Int = 0
    private var prefetchedLength: Int = 0
    private var opened = false

    override fun open(dataSpec: DataSpec): Long {
        currentUri = dataSpec.uri
        if (dataSpec.uri.scheme != "ytstream") {
            val d = fallbackFactory.createDataSource()
            delegate = d
            return d.open(dataSpec)
        }

        transferInitializing(dataSpec)
        val vid = YouTubeClient.extractVideoIdFromStreamUri(dataSpec.uri.toString())
            ?: throw IOException("Invalid YouTube stream URI: ${dataSpec.uri}")
        videoId = vid
        readPos = dataSpec.position.coerceAtLeast(0L)
        remainingRequested = dataSpec.length

        openInitialWithFallback()

        opened = true
        transferStarted(dataSpec)

        return when {
            remainingRequested != C.LENGTH_UNSET.toLong() -> remainingRequested
            totalLength > 0L -> (totalLength - readPos).coerceAtLeast(0L)
            else -> C.LENGTH_UNSET.toLong()
        }
    }

    /**
     * Tries ranked candidates across profiles (VISIONOS -> fresh VISIONOS -> ANDROID_VR -> IOS),
     * formats (MP4 -> Opus/WebM), and range modes (`&range=` -> HTTP `Range:`) until one
     * actually delivers real audio bytes.
     */
    private fun openInitialWithFallback() {
        var lastError: IOException? = null
        val triedUrls = HashSet<String>()

        for (attempt in 0..3) {
            val formats = try {
                ytClient.resolveFormatsForAttemptBlocking(videoId, attempt)
            } catch (e: IOException) {
                Log.w(TAG, "Profile attempt $attempt failed for $videoId: ${e.message}")
                lastError = e
                continue
            }

            // On attempt 0/1 try up to 2 formats (best MP4 + best Opus); on fallback clients try top 2 too
            for ((fmtIdx, fmt) in formats.take(2).withIndex()) {
                val modes = if (attempt == 0 && fmtIdx == 0) {
                    listOf(RangeMode.QUERY_PARAM, RangeMode.HTTP_HEADER)
                } else {
                    listOf(RangeMode.QUERY_PARAM)
                }

                for (mode in modes) {
                    val key = "${fmt.url}|$mode"
                    if (!triedUrls.add(key)) continue
                    try {
                        applyFormat(fmt, mode)
                        openVerifiedChunk()
                        return
                    } catch (e: IOException) {
                        Log.w(TAG, "Candidate failed (attempt=$attempt fmt=$fmtIdx mode=$mode): ${e.message}")
                        closeActiveChunk()
                        lastError = e
                    }
                }
            }
        }
        throw lastError ?: IOException("Unable to stream YouTube audio ($videoId)")
    }

    private fun applyFormat(fmt: YouTubeClient.AudioFormat, mode: RangeMode) {
        mediaUrl = fmt.url
        userAgent = fmt.userAgent
        rangeMode = mode
        totalLength = fmt.contentLength ?: parseClen(fmt.url) ?: C.LENGTH_UNSET.toLong()
        pinnedHttp = YouTubeClient.clientForMediaUrl(baseHttp, mediaUrl)
    }

    private fun closeActiveChunk() {
        runCatching { activeStream?.close() }
        runCatching { activeResponse?.close() }
        activeStream = null
        activeResponse = null
        bytesReadInChunk = 0L
        prefetched = null
        prefetchedOffset = 0
        prefetchedLength = 0
    }

    private fun buildChunkRequest(chunkEnd: Long): Request {
        val builder = Request.Builder()
            .header("User-Agent", userAgent)
            .header("Accept-Encoding", "identity")
            .get()

        when (rangeMode) {
            RangeMode.QUERY_PARAM -> {
                val targetUrl = if (chunkEnd >= readPos) {
                    val sep = if (mediaUrl.contains('?')) '&' else '?'
                    "${mediaUrl}${sep}range=$readPos-$chunkEnd"
                } else {
                    mediaUrl
                }
                builder.url(targetUrl)
            }
            RangeMode.HTTP_HEADER -> {
                builder.url(mediaUrl)
                if (chunkEnd >= readPos) {
                    builder.header("Range", "bytes=$readPos-$chunkEnd")
                }
            }
        }
        return builder.build()
    }

    /**
     * Opens a chunk and verifies that at least 1 real audio byte arrives (catching 0-byte 200s
     * and HTML error bodies immediately before committing to ExoPlayer).
     */
    private fun openVerifiedChunk() {
        closeActiveChunk()
        if (totalLength > 0L && readPos >= totalLength) return
        if (remainingRequested == 0L) return

        val chunkEnd = computeChunkEnd()
        val req = buildChunkRequest(chunkEnd)
        val resp = pinnedHttp.newCall(req).execute()
        if (!resp.isSuccessful) {
            val code = resp.code
            resp.close()
            throw IOException("YouTube audio stream HTTP $code")
        }

        val contentType = resp.header("Content-Type").orEmpty()
        if (contentType.contains("text/html", ignoreCase = true)) {
            resp.close()
            throw IOException("Unexpected HTML response from YouTube stream")
        }

        val body = resp.body
        if (body == null) {
            resp.close()
            throw IOException("Empty googlevideo response body")
        }

        if (body.contentLength() == 0L) {
            resp.close()
            throw IOException("Zero-length chunk from YouTube stream")
        }

        if (totalLength <= 0L) {
            parseTotalFromContentRange(resp.header("Content-Range"))?.let { totalLength = it }
            if (totalLength <= 0L && chunkEnd < readPos) {
                val cl = body.contentLength()
                if (cl > 0L) totalLength = readPos + cl
            }
        }

        val stream = body.byteStream()
        val probe = ByteArray(PROBE_BUF_BYTES)
        val firstRead = try {
            stream.read(probe)
        } catch (e: IOException) {
            runCatching { stream.close() }
            runCatching { resp.close() }
            throw e
        }

        if (firstRead <= 0) {
            runCatching { stream.close() }
            runCatching { resp.close() }
            throw IOException("Zero bytes delivered at offset $readPos")
        }

        activeResponse = resp
        activeStream = stream
        prefetched = probe
        prefetchedOffset = 0
        prefetchedLength = firstRead
        bytesReadInChunk = firstRead.toLong()
    }

    /** Opens the next mid-stream chunk, refreshing URL/format once if YouTube rotated or 403'd it. */
    private fun openNextChunkWithRefresh() {
        try {
            openVerifiedChunk()
            return
        } catch (firstErr: IOException) {
            Log.w(TAG, "Mid-stream chunk failed at $readPos, refreshing URL: ${firstErr.message}")
            closeActiveChunk()
            // Refresh stream URL cleanly with fresh visitorData / fallback formats
            val formats = try {
                ytClient.resolveFormatsForAttemptBlocking(videoId, attempt = 1)
            } catch (_: IOException) {
                ytClient.resolveFormatsForAttemptBlocking(videoId, attempt = 2)
            }
            val matching = formats.firstOrNull {
                (mediaUrl.contains("mime=audio%2Fmp4") && it.isMp4) ||
                    (mediaUrl.contains("mime=audio%2Fwebm") && !it.isMp4)
            } ?: formats.first()
            applyFormat(matching, rangeMode)
            openVerifiedChunk()
        }
    }

    private fun computeChunkEnd(): Long {
        val byChunk = readPos + CHUNK_BYTES - 1L
        val byReq = if (remainingRequested > 0L) readPos + remainingRequested - 1L else Long.MAX_VALUE
        val byTotal = if (totalLength > 0L) totalLength - 1L else Long.MAX_VALUE
        return min(byChunk, min(byReq, byTotal))
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        delegate?.let { return it.read(buffer, offset, length) }
        if (length == 0) return 0
        if (remainingRequested == 0L) return C.RESULT_END_OF_INPUT
        if (totalLength > 0L && readPos >= totalLength) return C.RESULT_END_OF_INPUT

        // Drain prefetched probe bytes first
        val pre = prefetched
        if (pre != null && prefetchedOffset < prefetchedLength) {
            val avail = prefetchedLength - prefetchedOffset
            val toCopy = min(
                length,
                if (remainingRequested > 0L) min(avail.toLong(), remainingRequested).toInt() else avail,
            )
            System.arraycopy(pre, prefetchedOffset, buffer, offset, toCopy)
            prefetchedOffset += toCopy
            if (prefetchedOffset >= prefetchedLength) {
                prefetched = null
                prefetchedOffset = 0
                prefetchedLength = 0
            }
            readPos += toCopy
            if (remainingRequested > 0L) remainingRequested -= toCopy
            bytesTransferred(toCopy)
            return toCopy
        }

        var emptyChunkTransitions = 0
        while (true) {
            if (activeStream == null) {
                if (totalLength > 0L && readPos >= totalLength) return C.RESULT_END_OF_INPUT
                if (remainingRequested == 0L) return C.RESULT_END_OF_INPUT
                openNextChunkWithRefresh()
                // After openVerifiedChunk(), prefetched bytes are ready to return immediately
                val nextPre = prefetched
                if (nextPre != null && prefetchedOffset < prefetchedLength) {
                    val avail = prefetchedLength - prefetchedOffset
                    val toCopy = min(
                        length,
                        if (remainingRequested > 0L) min(avail.toLong(), remainingRequested).toInt() else avail,
                    )
                    System.arraycopy(nextPre, prefetchedOffset, buffer, offset, toCopy)
                    prefetchedOffset += toCopy
                    if (prefetchedOffset >= prefetchedLength) {
                        prefetched = null
                        prefetchedOffset = 0
                        prefetchedLength = 0
                    }
                    readPos += toCopy
                    if (remainingRequested > 0L) remainingRequested -= toCopy
                    bytesTransferred(toCopy)
                    return toCopy
                }
                if (activeStream == null) return C.RESULT_END_OF_INPUT
            }

            val maxRead = if (remainingRequested > 0L) {
                min(length.toLong(), remainingRequested).toInt()
            } else {
                length
            }
            val n = activeStream!!.read(buffer, offset, maxRead)
            if (n > 0) {
                readPos += n
                bytesReadInChunk += n
                if (remainingRequested > 0L) remainingRequested -= n
                bytesTransferred(n)
                return n
            }

            // Current range chunk reached EOF
            val hadBytes = bytesReadInChunk > 0L
            closeActiveChunk()
            if (totalLength > 0L && readPos >= totalLength) return C.RESULT_END_OF_INPUT
            if (remainingRequested == 0L) return C.RESULT_END_OF_INPUT
            if (totalLength <= 0L) return C.RESULT_END_OF_INPUT
            if (!hadBytes) {
                emptyChunkTransitions++
                if (emptyChunkTransitions >= 2) {
                    throw IOException("Stalled on empty YouTube chunk at offset $readPos")
                }
            }
        }
    }

    override fun getUri(): Uri? = delegate?.uri ?: currentUri

    override fun close() {
        delegate?.let {
            it.close()
            delegate = null
            return
        }
        closeActiveChunk()
        if (opened) {
            opened = false
            transferEnded()
        }
        currentUri = null
    }

    class Factory(
        private val baseHttp: OkHttpClient,
        private val ytClient: YouTubeClient,
        private val fallbackFactory: DataSource.Factory,
    ) : DataSource.Factory {
        override fun createDataSource(): DataSource =
            YouTubeDataSource(baseHttp, ytClient, fallbackFactory)
    }
}
