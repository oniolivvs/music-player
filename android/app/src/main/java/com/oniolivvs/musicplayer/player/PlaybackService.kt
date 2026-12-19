package com.oniolivvs.musicplayer.player

import android.app.PendingIntent
import android.content.Intent
import android.media.audiofx.LoudnessEnhancer
import android.net.Uri
import android.os.Bundle
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.oniolivvs.musicplayer.MainActivity
import com.oniolivvs.musicplayer.MusicPlayerApp
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Collections

/**
 * Official AndroidX Media3 `MediaSessionService` owning `ExoPlayer` lifecycle.
 *
 * Guarantees rock-solid background playback when the screen locks or the UI closes:
 * - Foreground media notification + lock-screen & Bluetooth AVRCP transport controls.
 * - Automatic audio focus handling (pauses on calls / ducks on navigation prompts).
 * - Auto-pause when headphones disconnect (`setHandleAudioBecomingNoisy(true)`).
 * - Network + CPU wake lock (`WAKE_MODE_NETWORK`) + generous 25–90 s read-ahead buffer.
 * - Multi-tier YouTube playback: [YouTubeDataSource] direct MP4/Opus chunks with automatic
 *   last-resort fallback to YouTube's signed HLS audio stream (`media3-exoplayer-hls`).
 */
class PlaybackService : MediaSessionService() {

    companion object {
        private const val TAG = "PlaybackService"
        const val CMD_SET_NORMALIZE = "com.oniolivvs.musicplayer.SET_NORMALIZE"
        const val CMD_RETRY_CURRENT = "com.oniolivvs.musicplayer.RETRY_CURRENT"
        const val EXTRA_NORMALIZE = "normalize"
    }

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var mediaSession: MediaSession? = null
    private var player: ExoPlayer? = null
    private var loudnessEnhancer: LoudnessEnhancer? = null
    private var loudnessSessionId: Int = C.AUDIO_SESSION_ID_UNSET
    private var normalizeEnabled: Boolean = true
    private val hlsFallbackAttempted = Collections.synchronizedSet(HashSet<String>())

    @OptIn(UnstableApi::class)
    override fun onCreate() {
        super.onCreate()
        val app = application as MusicPlayerApp
        val ytClient = app.youTubeClient
        normalizeEnabled = app.store.loadSettings().normalizeDefault

        val okHttpFactory = OkHttpDataSource.Factory(app.httpClient)
            .setUserAgent(YouTubeClient.VISIONOS_UA)
        val localAndHttpFallback = DefaultDataSource.Factory(this, okHttpFactory)
        val dataSourceFactory = YouTubeDataSource.Factory(app.httpClient, ytClient, localAndHttpFallback)

        val mediaSourceFactory = DefaultMediaSourceFactory(dataSourceFactory)
            .setLoadErrorHandlingPolicy(DefaultLoadErrorHandlingPolicy(/* minimumLoadableRetryCount = */ 2))

        val loadControl = DefaultLoadControl.Builder()
            .setBufferDurationsMs(
                /* minBufferMs = */ 25_000,
                /* maxBufferMs = */ 90_000,
                /* bufferForPlaybackMs = */ 1_200,
                /* bufferForPlaybackAfterRebufferMs = */ 2_500,
            )
            .setPrioritizeTimeOverSizeThresholds(true)
            .build()

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val exo = ExoPlayer.Builder(this)
            .setMediaSourceFactory(mediaSourceFactory)
            .setLoadControl(loadControl)
            .setAudioAttributes(audioAttributes, /* handleAudioFocus = */ true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()

        exo.addListener(object : Player.Listener {
            override fun onAudioSessionIdChanged(audioSessionId: Int) {
                attachLoudness(audioSessionId)
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_READY) {
                    attachLoudness(exo.audioSessionId)
                    exo.currentMediaItem?.mediaId?.let { hlsFallbackAttempted.remove(it) }
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                val item = exo.currentMediaItem ?: return
                val uri = item.localConfiguration?.uri?.toString().orEmpty()
                if (!uri.startsWith("ytstream://")) return
                val videoId = YouTubeClient.extractVideoIdFromStreamUri(uri) ?: return
                val attemptKey = "${item.mediaId}@${exo.currentMediaItemIndex}"
                if (!hlsFallbackAttempted.add(attemptKey)) return

                val failedIndex = exo.currentMediaItemIndex
                Log.w(TAG, "Direct stream failed for $videoId (${error.message}); attempting HLS fallback")
                serviceScope.launch {
                    val hls = withContext(Dispatchers.IO) {
                        ytClient.resolveHlsAudioUrlBlocking(videoId)
                    }
                    if (hls == null) return@launch
                    val p = player ?: return@launch
                    if (p.currentMediaItemIndex != failedIndex || p.currentMediaItem?.mediaId != item.mediaId) {
                        return@launch
                    }
                    val hlsItem = MediaItem.Builder()
                        .setMediaId(item.mediaId)
                        .setUri(Uri.parse(hls.first))
                        .setMimeType(MimeTypes.APPLICATION_M3U8)
                        .setMediaMetadata(item.mediaMetadata)
                        .build()
                    p.replaceMediaItem(failedIndex, hlsItem)
                    p.prepare()
                    p.play()
                }
            }
        })
        player = exo

        val launchIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val callback = object : MediaSession.Callback {
            override fun onConnect(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
            ): MediaSession.ConnectionResult {
                val cmds = MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon()
                    .add(SessionCommand(CMD_SET_NORMALIZE, Bundle.EMPTY))
                    .add(SessionCommand(CMD_RETRY_CURRENT, Bundle.EMPTY))
                    .build()
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                    .setAvailableSessionCommands(cmds)
                    .build()
            }

            override fun onCustomCommand(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                customCommand: SessionCommand,
                args: Bundle,
            ): ListenableFuture<SessionResult> {
                when (customCommand.customAction) {
                    CMD_SET_NORMALIZE -> {
                        normalizeEnabled = args.getBoolean(EXTRA_NORMALIZE, true)
                        player?.let { attachLoudness(it.audioSessionId) }
                        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                    }
                    CMD_RETRY_CURRENT -> {
                        val p = player
                        val item = p?.currentMediaItem
                        if (p != null && item != null) {
                            val idx = p.currentMediaItemIndex
                            val mediaId = item.mediaId
                            val vid = if (mediaId.startsWith("yt:")) mediaId.removePrefix("yt:") else null
                            if (vid != null) {
                                ytClient.invalidatePlayer(vid)
                                ytClient.invalidateVisitorData()
                                hlsFallbackAttempted.remove("$mediaId@$idx")
                                val freshItem = MediaItem.Builder()
                                    .setMediaId(mediaId)
                                    .setUri(Uri.parse("ytstream://video/$vid"))
                                    .setMediaMetadata(item.mediaMetadata)
                                    .build()
                                p.replaceMediaItem(idx, freshItem)
                            }
                            p.prepare()
                            p.play()
                        }
                        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                    }
                }
                return super.onCustomCommand(session, controller, customCommand, args)
            }
        }

        mediaSession = MediaSession.Builder(this, exo)
            .setSessionActivity(sessionActivity)
            .setCallback(callback)
            .build()
    }

    private fun attachLoudness(sessionId: Int) {
        if (sessionId == C.AUDIO_SESSION_ID_UNSET || sessionId <= 0) return
        runCatching {
            val existing = loudnessEnhancer
            if (existing != null && loudnessSessionId == sessionId) {
                existing.setTargetGain(if (normalizeEnabled) 220 else 0)
                existing.enabled = normalizeEnabled
                return
            }
            existing?.release()
            loudnessEnhancer = if (normalizeEnabled) {
                LoudnessEnhancer(sessionId).apply {
                    setTargetGain(220) // gentle +2.2 dB mobile loudness polish
                    enabled = true
                }
            } else {
                null
            }
            loudnessSessionId = if (loudnessEnhancer != null) sessionId else C.AUDIO_SESSION_ID_UNSET
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
        mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        val p = player
        if (p == null || !p.playWhenReady || p.mediaItemCount == 0) {
            stopSelf()
        }
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        serviceScope.cancel()
        runCatching { loudnessEnhancer?.release() }
        loudnessEnhancer = null
        loudnessSessionId = C.AUDIO_SESSION_ID_UNSET
        mediaSession?.run {
            player.release()
            release()
        }
        mediaSession = null
        player = null
        super.onDestroy()
    }
}
