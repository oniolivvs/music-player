package com.oniolivvs.musicplayer.player

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Bundle
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.oniolivvs.musicplayer.model.RepeatMode
import com.oniolivvs.musicplayer.model.SleepTimerMode
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.normKey
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

data class PlayerUiState(
    val queue: List<Track> = emptyList(),
    val currentIndex: Int = -1,
    val isPlaying: Boolean = false,
    val isBuffering: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val bufferedMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeatMode: RepeatMode = RepeatMode.OFF,
    val playbackSpeed: Float = 1.0f,
    val sleepTimer: SleepTimerMode = SleepTimerMode.OFF,
    val sleepRemainingMs: Long = 0L,
    val lastError: String? = null,
) {
    val currentTrack: Track?
        get() = queue.getOrNull(currentIndex)
}

/**
 * Connects to [PlaybackService] via Media3 `MediaController` and exposes a clean reactive
 * [StateFlow] of live playback, progress, queue, shuffle, repeat, and errors.
 */
class PlayerController(
    private val context: Context,
    private val onTrackChanged: (Track) -> Unit,
    private val onError: (String) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _state = MutableStateFlow(PlayerUiState())
    val state: StateFlow<PlayerUiState> = _state.asStateFlow()

    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var controller: MediaController? = null
    private var pendingAction: ((MediaController) -> Unit)? = null
    private val trackLookup = LinkedHashMap<String, Track>()
    private var lastNotifiedPath: String? = null
    private var sleepDeadlineMs: Long = 0L
    private var sleepEndOfTrack: Boolean = false

    fun connect() {
        if (controllerFuture != null) return
        val token = SessionToken(context, ComponentName(context, PlaybackService::class.java))
        val future = MediaController.Builder(context, token).buildAsync()
        controllerFuture = future
        future.addListener(
            {
                val mc = runCatching { future.get() }.getOrNull() ?: return@addListener
                controller = mc
                mc.addListener(listener)
                pendingAction?.let { action ->
                    pendingAction = null
                    action(mc)
                }
                syncFromController(mc)
            },
            ContextCompat.getMainExecutor(context),
        )

        scope.launch {
            while (isActive) {
                controller?.let { mc ->
                    if (mc.isPlaying || mc.playbackState == Player.STATE_BUFFERING) {
                        _state.update {
                            it.copy(
                                positionMs = mc.currentPosition.coerceAtLeast(0L),
                                durationMs = mc.duration.takeIf { d -> d > 0L }
                                    ?: (it.currentTrack?.durationSecs?.times(1000L) ?: 0L),
                                bufferedMs = mc.bufferedPosition.coerceAtLeast(0L),
                            )
                        }
                    }
                    if (sleepDeadlineMs > 0L) {
                        val rem = sleepDeadlineMs - System.currentTimeMillis()
                        if (rem <= 0L) {
                            sleepDeadlineMs = 0L
                            mc.pause()
                            _state.update { it.copy(sleepTimer = SleepTimerMode.OFF, sleepRemainingMs = 0L) }
                        } else {
                            _state.update { it.copy(sleepRemainingMs = rem) }
                        }
                    }
                }
                delay(250L)
            }
        }
    }

    fun release() {
        controller?.removeListener(listener)
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        controller = null
    }

    private val listener = object : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            syncFromController(player)
        }

        override fun onPlayerError(error: PlaybackException) {
            val msg = error.cause?.localizedMessage ?: error.localizedMessage ?: "Playback failed"
            _state.update { it.copy(lastError = msg, isBuffering = false, isPlaying = false) }
            onError(msg)
        }
    }

    private fun syncFromController(p: Player) {
        val count = p.mediaItemCount
        val currentQueue = buildList(count) {
            for (i in 0 until count) {
                val item = p.getMediaItemAt(i)
                val tr = trackLookup[item.mediaId] ?: Track(
                    path = item.mediaId,
                    title = item.mediaMetadata.title?.toString().orEmpty(),
                    artist = item.mediaMetadata.artist?.toString().orEmpty(),
                    album = item.mediaMetadata.albumTitle?.toString().orEmpty(),
                    thumbnail = item.mediaMetadata.artworkUri?.toString().orEmpty(),
                )
                add(tr)
            }
        }
        val idx = if (count > 0) p.currentMediaItemIndex.coerceIn(0, count - 1) else -1
        val rep = when (p.repeatMode) {
            Player.REPEAT_MODE_ONE -> RepeatMode.ONE
            Player.REPEAT_MODE_ALL -> RepeatMode.ALL
            else -> RepeatMode.OFF
        }
        val current = currentQueue.getOrNull(idx)
        val dur = p.duration.takeIf { it > 0L } ?: (current?.durationSecs?.times(1000L) ?: 0L)
        val activeErr = p.playerError?.let { err ->
            err.cause?.localizedMessage ?: err.localizedMessage ?: "Playback failed"
        }
        _state.update {
            it.copy(
                queue = currentQueue,
                currentIndex = idx,
                isPlaying = p.isPlaying,
                isBuffering = p.playbackState == Player.STATE_BUFFERING,
                positionMs = p.currentPosition.coerceAtLeast(0L),
                durationMs = dur,
                bufferedMs = p.bufferedPosition.coerceAtLeast(0L),
                shuffle = p.shuffleModeEnabled,
                repeatMode = rep,
                lastError = when {
                    p.playbackState == Player.STATE_READY || p.isPlaying -> null
                    activeErr != null -> activeErr
                    else -> it.lastError
                },
            )
        }
        if (current != null && current.path != lastNotifiedPath) {
            val hadPrevious = lastNotifiedPath != null
            lastNotifiedPath = current.path
            if (hadPrevious && sleepEndOfTrack) {
                sleepEndOfTrack = false
                p.pause()
                _state.update { it.copy(sleepTimer = SleepTimerMode.OFF, sleepRemainingMs = 0L, isPlaying = false) }
            }
            onTrackChanged(current)
        }
    }

    private fun toMediaItem(track: Track): MediaItem {
        trackLookup[track.path] = track
        val meta = MediaMetadata.Builder()
            .setTitle(track.displayTitle)
            .setArtist(track.displayArtist)
            .setAlbumTitle(track.displayAlbum.takeUnless { it == "—" })
            .apply {
                track.artworkUri?.let { setArtworkUri(Uri.parse(it)) }
            }
            .build()
        return MediaItem.Builder()
            .setMediaId(track.path)
            .setUri(Uri.parse(track.mediaUri))
            .setMediaMetadata(meta)
            .build()
    }

    fun playTracks(tracks: List<Track>, startIndex: Int = 0, shuffle: Boolean? = null) {
        if (tracks.isEmpty()) return
        val mc = controller
        if (mc == null) {
            pendingAction = { playTracks(tracks, startIndex, shuffle) }
            connect()
            return
        }
        val idx = startIndex.coerceIn(0, tracks.lastIndex)
        val items = tracks.map { toMediaItem(it) }
        _state.update { it.copy(lastError = null) }
        if (shuffle != null) {
            mc.shuffleModeEnabled = shuffle
        }
        mc.setMediaItems(items, idx, 0L)
        mc.prepare()
        mc.play()
        syncFromController(mc)
    }

    fun playNext(track: Track) {
        val mc = controller ?: return
        if (mc.mediaItemCount == 0) {
            playTracks(listOf(track), 0)
            return
        }
        val insertAt = (mc.currentMediaItemIndex + 1).coerceAtMost(mc.mediaItemCount)
        mc.addMediaItem(insertAt, toMediaItem(track))
        syncFromController(mc)
    }

    fun addToQueue(track: Track) {
        val mc = controller ?: return
        if (mc.mediaItemCount == 0) {
            playTracks(listOf(track), 0)
            return
        }
        mc.addMediaItem(toMediaItem(track))
        syncFromController(mc)
    }

    fun jumpToQueueIndex(index: Int) {
        val mc = controller ?: return
        if (index !in 0 until mc.mediaItemCount) return
        mc.seekTo(index, 0L)
        mc.play()
    }

    fun removeQueueIndex(index: Int) {
        val mc = controller ?: return
        if (index !in 0 until mc.mediaItemCount) return
        mc.removeMediaItem(index)
        syncFromController(mc)
    }

    fun moveQueueItem(from: Int, to: Int) {
        val mc = controller ?: return
        if (from !in 0 until mc.mediaItemCount || to !in 0 until mc.mediaItemCount || from == to) return
        mc.moveMediaItem(from, to)
        syncFromController(mc)
    }

    fun togglePlayPause() {
        val mc = controller ?: return
        if (mc.isPlaying) {
            mc.pause()
        } else {
            if (mc.playbackState == Player.STATE_IDLE || mc.playerError != null) {
                retryCurrentTrack()
                return
            }
            if (mc.playbackState == Player.STATE_ENDED && mc.mediaItemCount > 0) {
                mc.seekTo(0, 0L)
            }
            mc.play()
        }
    }

    fun retryCurrentTrack() {
        val mc = controller ?: return
        if (mc.mediaItemCount == 0) return
        _state.update { it.copy(lastError = null, isBuffering = true) }
        mc.sendCustomCommand(SessionCommand(PlaybackService.CMD_RETRY_CURRENT, Bundle.EMPTY), Bundle.EMPTY)
    }

    fun skipNext() {
        val mc = controller ?: return
        if (mc.hasNextMediaItem()) {
            mc.seekToNextMediaItem()
            mc.play()
        } else if (mc.mediaItemCount > 0) {
            mc.seekTo(0, 0L)
            mc.play()
        }
    }

    fun skipPrev() {
        val mc = controller ?: return
        if (mc.currentPosition > 3_500L) {
            mc.seekTo(0L)
        } else if (mc.hasPreviousMediaItem()) {
            mc.seekToPreviousMediaItem()
            mc.play()
        } else {
            mc.seekTo(0L)
        }
    }

    fun seekTo(positionMs: Long) {
        val mc = controller ?: return
        val clamped = positionMs.coerceAtLeast(0L)
        mc.seekTo(clamped)
        _state.update { it.copy(positionMs = clamped) }
    }

    fun toggleShuffle() {
        val mc = controller ?: return
        mc.shuffleModeEnabled = !mc.shuffleModeEnabled
        syncFromController(mc)
    }

    fun cycleRepeatMode() {
        val mc = controller ?: return
        mc.repeatMode = when (mc.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
        syncFromController(mc)
    }

    fun restoreQueue(tracks: List<Track>, startIndex: Int, positionMs: Long) {
        if (tracks.isEmpty()) return
        val mc = controller
        if (mc == null) {
            pendingAction = { restoreQueue(tracks, startIndex, positionMs) }
            connect()
            return
        }
        if (mc.mediaItemCount > 0) return
        val idx = startIndex.coerceIn(0, tracks.lastIndex)
        val items = tracks.map { toMediaItem(it) }
        mc.setMediaItems(items, idx, positionMs.coerceAtLeast(0L))
        mc.prepare()
        mc.pause()
        syncFromController(mc)
    }

    fun applyDefaultPlaybackSettings(shuffle: Boolean, repeatMode: RepeatMode, speed: Float) {
        val clamped = speed.coerceIn(0.5f, 2.0f)
        val mc = controller
        if (mc == null) {
            _state.update { it.copy(shuffle = shuffle, repeatMode = repeatMode, playbackSpeed = clamped) }
            return
        }
        mc.shuffleModeEnabled = shuffle
        mc.repeatMode = when (repeatMode) {
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
        }
        mc.setPlaybackSpeed(clamped)
        _state.update { it.copy(playbackSpeed = clamped) }
        syncFromController(mc)
    }

    fun setPlaybackSpeed(speed: Float) {
        val clamped = speed.coerceIn(0.5f, 2.0f)
        controller?.setPlaybackSpeed(clamped)
        _state.update { it.copy(playbackSpeed = clamped) }
    }

    fun setSleepTimer(mode: SleepTimerMode) {
        when (mode) {
            SleepTimerMode.OFF -> {
                sleepDeadlineMs = 0L
                sleepEndOfTrack = false
                _state.update { it.copy(sleepTimer = mode, sleepRemainingMs = 0L) }
            }
            SleepTimerMode.END_OF_TRACK -> {
                sleepDeadlineMs = 0L
                sleepEndOfTrack = true
                _state.update { it.copy(sleepTimer = mode, sleepRemainingMs = 0L) }
            }
            else -> {
                sleepEndOfTrack = false
                val dur = mode.minutes * 60_000L
                sleepDeadlineMs = System.currentTimeMillis() + dur
                _state.update { it.copy(sleepTimer = mode, sleepRemainingMs = dur) }
            }
        }
    }

    fun replaceTrackInQueue(oldPath: String, replacement: Track, autoPlayIfCurrent: Boolean = true) {
        val mc = controller ?: return
        val oldK = normKey(oldPath)
        val curIdx = mc.currentMediaItemIndex
        var replacedCurrent = false
        for (i in 0 until mc.mediaItemCount) {
            if (normKey(mc.getMediaItemAt(i).mediaId) == oldK) {
                mc.replaceMediaItem(i, toMediaItem(replacement))
                if (i == curIdx) replacedCurrent = true
            }
        }
        if (replacedCurrent && autoPlayIfCurrent) {
            mc.seekTo(curIdx, 0L)
            mc.prepare()
            mc.play()
        }
        syncFromController(mc)
    }

    fun setNormalization(enabled: Boolean) {
        val mc = controller ?: return
        val args = Bundle().apply { putBoolean(PlaybackService.EXTRA_NORMALIZE, enabled) }
        mc.sendCustomCommand(SessionCommand(PlaybackService.CMD_SET_NORMALIZE, Bundle.EMPTY), args)
    }
}
