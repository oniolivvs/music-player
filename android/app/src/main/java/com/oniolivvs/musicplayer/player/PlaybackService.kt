package com.oniolivvs.musicplayer.player

import android.app.PendingIntent
import android.content.Intent
import android.media.audiofx.LoudnessEnhancer
import android.os.Bundle
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.oniolivvs.musicplayer.MainActivity
import com.oniolivvs.musicplayer.MusicPlayerApp
import com.oniolivvs.musicplayer.youtube.YouTubeClient

/**
 * Official AndroidX Media3 `MediaSessionService` owning `ExoPlayer` lifecycle.
 *
 * Guarantees rock-solid background playback when the screen locks or the UI closes:
 * - Foreground media notification + lock-screen & Bluetooth AVRCP transport controls.
 * - Automatic audio focus handling (pauses on calls / ducks on navigation prompts).
 * - Auto-pause when headphones disconnect (`setHandleAudioBecomingNoisy(true)`).
 * - Network + CPU wake lock (`WAKE_MODE_NETWORK`) + generous 25–90 s read-ahead buffer.
 * - Just-in-time `ResolvingDataSource` resolving `ytstream://<videoId>` transparently on
 *   ExoPlayer's background IO thread with `ANDROID_VR` UA so expired URLs never break queues!
 */
class PlaybackService : MediaSessionService() {

    companion object {
        const val CMD_SET_NORMALIZE = "com.oniolivvs.musicplayer.SET_NORMALIZE"
        const val EXTRA_NORMALIZE = "normalize"
    }

    private var mediaSession: MediaSession? = null
    private var player: ExoPlayer? = null
    private var loudnessEnhancer: LoudnessEnhancer? = null
    private var normalizeEnabled: Boolean = true

    @OptIn(UnstableApi::class)
    override fun onCreate() {
        super.onCreate()
        val app = application as MusicPlayerApp
        val ytClient = app.youTubeClient
        normalizeEnabled = app.store.loadSettings().normalizeDefault

        val okHttpFactory = OkHttpDataSource.Factory(app.httpClient)
            .setUserAgent(YouTubeClient.VR_UA)
        val localAndHttpFallback = DefaultDataSource.Factory(this, okHttpFactory)
        val dataSourceFactory = YouTubeDataSource.Factory(app.httpClient, ytClient, localAndHttpFallback)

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
            .setMediaSourceFactory(DefaultMediaSourceFactory(dataSourceFactory))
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
                if (customCommand.customAction == CMD_SET_NORMALIZE) {
                    normalizeEnabled = args.getBoolean(EXTRA_NORMALIZE, true)
                    player?.let { attachLoudness(it.audioSessionId) }
                    return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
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
            loudnessEnhancer?.release()
            loudnessEnhancer = LoudnessEnhancer(sessionId).apply {
                setTargetGain(if (normalizeEnabled) 220 else 0) // gentle +2.2 dB mobile loudness polish
                enabled = normalizeEnabled
            }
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
        runCatching { loudnessEnhancer?.release() }
        loudnessEnhancer = null
        mediaSession?.run {
            player.release()
            release()
        }
        mediaSession = null
        player = null
        super.onDestroy()
    }
}
