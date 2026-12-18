package com.oniolivvs.musicplayer.player

import android.net.Uri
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
 * Custom Media3 `DataSource` for `ytstream://<videoId>` URIs.
 *
 * Why a dedicated DataSource instead of stock `OkHttpDataSource`:
 * 1. `googlevideo.com` rejects standard HTTP `Range:` headers with `HTTP 403`, expecting its
 *    own `&range=start-end` query parameter instead (including at offset 0).
 * 2. Translates ExoPlayer seeks and sequential reads into unthrottled 1.5 MB `&range=` blocks.
 * 3. Pins DNS address family (IPv4 vs IPv6) to match the URL's `ip=` parameter.
 * 4. Automatically refreshes expired stream URLs once on HTTP 403/410 (e.g. after long pauses).
 */
@OptIn(UnstableApi::class)
class YouTubeDataSource(
    private val baseHttp: OkHttpClient,
    private val ytClient: YouTubeClient,
    private val fallbackFactory: DataSource.Factory,
) : BaseDataSource(/* isNetwork = */ true) {

    companion object {
        private const val CHUNK_BYTES = 1536L * 1024L // 1.5 MB unthrottled googlevideo chunk
    }

    private var delegate: DataSource? = null
    private var currentUri: Uri? = null
    private var videoId: String = ""
    private var mediaUrl: String = ""
    private var userAgent: String = YouTubeClient.VR_UA
    private var pinnedHttp: OkHttpClient = baseHttp
    private var totalLength: Long = C.LENGTH_UNSET.toLong()
    private var readPos: Long = 0L
    private var remainingRequested: Long = C.LENGTH_UNSET.toLong()
    private var activeResponse: Response? = null
    private var activeStream: InputStream? = null
    private var opened = false

    override fun open(dataSpec: DataSpec): Long {
        currentUri = dataSpec.uri
        if (dataSpec.uri.scheme != "ytstream") {
            val d = fallbackFactory.createDataSource()
            delegate = d
            return d.open(dataSpec)
        }

        transferInitializing(dataSpec)
        val vid = dataSpec.uri.host?.takeIf { it.length == 11 }
            ?: dataSpec.uri.schemeSpecificPart.trimStart('/').take(11)
        videoId = vid
        readPos = dataSpec.position.coerceAtLeast(0L)
        remainingRequested = dataSpec.length

        resolveFormat(forceRefresh = false)
        openChunkWithRetry()

        opened = true
        transferStarted(dataSpec)

        return when {
            remainingRequested != C.LENGTH_UNSET.toLong() -> remainingRequested
            totalLength > 0L -> (totalLength - readPos).coerceAtLeast(0L)
            else -> C.LENGTH_UNSET.toLong()
        }
    }

    private fun resolveFormat(forceRefresh: Boolean) {
        val fmt = ytClient.resolveStreamUrlBlocking(videoId, forceRefresh = forceRefresh, preferMp4 = true)
        mediaUrl = fmt.url
        userAgent = fmt.userAgent
        totalLength = fmt.contentLength ?: parseClen(fmt.url) ?: C.LENGTH_UNSET.toLong()
        pinnedHttp = YouTubeClient.clientForMediaUrl(baseHttp, mediaUrl)
    }

    private fun parseClen(url: String): Long? {
        val q = url.substringAfter('?', "")
        for (kv in q.split('&')) {
            if (kv.startsWith("clen=")) {
                return kv.removePrefix("clen=").toLongOrNull()
            }
        }
        return null
    }

    private fun closeActiveChunk() {
        runCatching { activeStream?.close() }
        runCatching { activeResponse?.close() }
        activeStream = null
        activeResponse = null
    }

    private fun openChunkWithRetry() {
        closeActiveChunk()
        if (totalLength > 0L && readPos >= totalLength) return
        if (remainingRequested == 0L) return

        for (attempt in 0..1) {
            val chunkEnd = computeChunkEnd()
            val targetUrl = if (chunkEnd >= readPos) {
                val sep = if (mediaUrl.contains('?')) '&' else '?'
                "${mediaUrl}${sep}range=$readPos-$chunkEnd"
            } else {
                mediaUrl
            }
            val req = Request.Builder()
                .url(targetUrl)
                .header("User-Agent", userAgent)
                .get()
                .build()

            val resp = pinnedHttp.newCall(req).execute()
            if (resp.isSuccessful) {
                val body = resp.body
                if (body == null) {
                    resp.close()
                    throw IOException("Empty googlevideo response body")
                }
                if (totalLength <= 0L) {
                    val cl = body.contentLength()
                    if (cl > 0L) totalLength = readPos + cl
                }
                activeResponse = resp
                activeStream = body.byteStream()
                return
            }

            val code = resp.code
            resp.close()
            if (attempt == 0 && (code == 403 || code == 410 || code == 404)) {
                // Expired or IP-rotated URL: refresh once cleanly via Innertube
                resolveFormat(forceRefresh = true)
                continue
            }
            throw IOException("YouTube audio stream HTTP $code")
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

        while (true) {
            if (activeStream == null) {
                if (totalLength > 0L && readPos >= totalLength) return C.RESULT_END_OF_INPUT
                openChunkWithRetry()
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
                if (remainingRequested > 0L) remainingRequested -= n
                bytesTransferred(n)
                return n
            }
            // Current range chunk reached EOF: seamlessly open next chunk if more bytes remain
            closeActiveChunk()
            if (totalLength > 0L && readPos >= totalLength) return C.RESULT_END_OF_INPUT
            if (remainingRequested == 0L) return C.RESULT_END_OF_INPUT
            if (totalLength <= 0L) return C.RESULT_END_OF_INPUT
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
