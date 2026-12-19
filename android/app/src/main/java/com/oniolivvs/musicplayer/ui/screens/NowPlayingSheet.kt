package com.oniolivvs.musicplayer.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CloudDone
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.data.LyricsRepository
import com.oniolivvs.musicplayer.model.RepeatMode
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.formatDurationMs
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.BlurredArtworkBackdrop
import com.oniolivvs.musicplayer.ui.components.TrackArtwork
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@Composable
fun NowPlayingOverlay(
    ui: MainUiState,
    player: PlayerUiState,
    onDismiss: () -> Unit,
    onTogglePlay: () -> Unit,
    onSkipNext: () -> Unit,
    onSkipPrev: () -> Unit,
    onSeekTo: (Long) -> Unit,
    onToggleShuffle: () -> Unit,
    onCycleRepeat: () -> Unit,
    onToggleFavorite: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onDownloadOffline: (Track) -> Unit,
    onJumpQueue: (Int) -> Unit,
    onRemoveQueue: (Int) -> Unit,
    onReloadLyrics: (Track) -> Unit,
    onRetryPlayback: () -> Unit = {},
    onFindAlternative: (Track) -> Unit = {},
    onOpenSpeedAndSleep: () -> Unit = {},
) {
    val track = player.currentTrack ?: return
    val p = LocalMusicPalette.current
    var panel by remember { mutableIntStateOf(0) } // 0 = Player, 1 = Lyrics, 2 = Up Next
    var dragging by remember { mutableStateOf(false) }
    var dragFrac by remember { mutableFloatStateOf(0f) }

    val durMs = player.durationMs.coerceAtLeast(1L)
    val liveFrac = (player.positionMs.toFloat() / durMs.toFloat()).coerceIn(0f, 1f)
    val sliderVal = if (dragging) dragFrac else liveFrac
    val shownPosMs = if (dragging) (dragFrac * durMs).toLong() else player.positionMs
    val isOffline = ui.localTracks.any { it.path == track.path && it.localFile.isNotBlank() }

    Box(modifier = Modifier.fillMaxSize()) {
        BlurredArtworkBackdrop(artworkUri = track.artworkUri, enabled = true)

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(horizontal = 20.dp),
        ) {
            // Top bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 6.dp, bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = "Close", tint = p.tx1, modifier = Modifier.size(30.dp))
                }
                Column(
                    modifier = Modifier.weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("NOW PLAYING", color = p.tx3, style = MaterialTheme.typography.labelSmall, letterSpacing = 1.4.sp)
                    if (track.displayAlbum != "—") {
                        Text(track.displayAlbum, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                IconButton(onClick = { onFindAlternative(track) }) {
                    Icon(Icons.Rounded.SwapHoriz, contentDescription = "Alternative source", tint = p.tx2)
                }
                IconButton(onClick = onOpenSpeedAndSleep) {
                    val active = player.sleepTimer != com.oniolivvs.musicplayer.model.SleepTimerMode.OFF ||
                        kotlin.math.abs(player.playbackSpeed - 1.0f) > 0.02f
                    Icon(
                        imageVector = if (player.sleepTimer != com.oniolivvs.musicplayer.model.SleepTimerMode.OFF) Icons.Rounded.Bedtime else Icons.Rounded.Speed,
                        contentDescription = "Speed & Sleep timer",
                        tint = if (active) p.accent2 else p.tx2,
                    )
                }
                IconButton(onClick = { onAddToPlaylist(track) }) {
                    Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, contentDescription = "Add to playlist", tint = p.tx1)
                }
            }

            // Segmented view tabs: Player | Lyrics | Up Next
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.Center,
            ) {
                FilterChipPill(label = "Player", selected = panel == 0, onClick = { panel = 0 })
                Spacer(Modifier.width(8.dp))
                FilterChipPill(
                    label = "Lyrics",
                    selected = panel == 1,
                    leadingIcon = Icons.Rounded.Lyrics,
                    onClick = { panel = 1 },
                )
                Spacer(Modifier.width(8.dp))
                FilterChipPill(
                    label = "Up Next (${player.queue.size})",
                    selected = panel == 2,
                    leadingIcon = Icons.AutoMirrored.Rounded.QueueMusic,
                    onClick = { panel = 2 },
                )
            }

            Spacer(Modifier.height(14.dp))

            when (panel) {
                0 -> {
                    // Hero artwork
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        TrackArtwork(
                            artworkUri = track.artworkUri,
                            size = 310.dp,
                            cornerRadius = 20.dp,
                            modifier = Modifier
                                .fillMaxWidth(0.86f)
                                .aspectRatio(1f),
                        )
                    }

                    // Track title, artist, favorite, offline download
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                track.displayTitle,
                                style = MaterialTheme.typography.headlineSmall,
                                color = p.tx1,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Spacer(Modifier.height(3.dp))
                            Text(
                                track.displayArtist,
                                style = MaterialTheme.typography.bodyMedium,
                                color = p.tx2,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (track.videoId != null) {
                            IconButton(onClick = { if (!isOffline) onDownloadOffline(track) }) {
                                Icon(
                                    imageVector = if (isOffline) Icons.Rounded.CloudDone else Icons.Rounded.Download,
                                    contentDescription = "Download offline",
                                    tint = if (isOffline) p.good else p.tx2,
                                )
                            }
                        }
                        IconButton(onClick = { onToggleFavorite(track) }) {
                            val fav = ui.favorites.isFavorite(track.path)
                            Icon(
                                imageVector = if (fav) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = "Favorite",
                                tint = if (fav) p.accent2 else p.tx2,
                                modifier = Modifier.size(26.dp),
                            )
                        }
                    }

                    Spacer(Modifier.height(10.dp))

                    // Seek Slider + JetBrains Mono timestamps
                    Slider(
                        value = sliderVal,
                        onValueChange = {
                            dragging = true
                            dragFrac = it
                        },
                        onValueChangeFinished = {
                            dragging = false
                            onSeekTo((dragFrac * durMs).toLong())
                        },
                        colors = SliderDefaults.colors(
                            thumbColor = p.tx1,
                            activeTrackColor = p.accent2,
                            inactiveTrackColor = p.bg3,
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(formatDurationMs(shownPosMs), color = p.tx2, fontFamily = JetBrainsMonoFamily, fontSize = 11.5.sp)
                        Text(formatDurationMs(player.durationMs), color = p.tx3, fontFamily = JetBrainsMonoFamily, fontSize = 11.5.sp)
                    }

                    var slowBuffer by remember(track.path, player.isBuffering) { mutableStateOf(false) }
                    LaunchedEffect(track.path, player.isBuffering) {
                        if (player.isBuffering) {
                            kotlinx.coroutines.delay(9_000L)
                            slowBuffer = true
                        } else {
                            slowBuffer = false
                        }
                    }

                    val statusBanner = when {
                        !player.lastError.isNullOrBlank() -> player.lastError
                        slowBuffer && player.isBuffering -> "Stream slow to start — tap Retry"
                        else -> null
                    }
                    if (statusBanner != null) {
                        Spacer(Modifier.height(8.dp))
                        val bannerShape = RoundedCornerShape(12.dp)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(bannerShape)
                                .background(p.bg1.copy(alpha = 0.92f))
                                .border(1.dp, p.accent2.copy(alpha = 0.5f), bannerShape)
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = statusBanner,
                                color = p.tx1,
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Spacer(Modifier.width(8.dp))
                            ActionPill(
                                label = "Retry",
                                icon = Icons.Rounded.Refresh,
                                primary = true,
                                onClick = onRetryPlayback,
                            )
                        }
                    }

                    Spacer(Modifier.height(12.dp))

                    // Main transport controls
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 24.dp),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onToggleShuffle) {
                            Icon(
                                Icons.Rounded.Shuffle,
                                contentDescription = "Shuffle",
                                tint = if (player.shuffle) p.accent2 else p.tx3,
                                modifier = Modifier.size(24.dp),
                            )
                        }
                        IconButton(onClick = onSkipPrev, modifier = Modifier.size(48.dp)) {
                            Icon(Icons.Rounded.SkipPrevious, contentDescription = "Previous", tint = p.tx1, modifier = Modifier.size(34.dp))
                        }
                        Box(
                            modifier = Modifier
                                .size(68.dp)
                                .clip(CircleShape)
                                .background(p.tx1)
                                .clickable(onClick = onTogglePlay),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (player.isBuffering) {
                                CircularProgressIndicator(modifier = Modifier.size(26.dp), strokeWidth = 2.8.dp, color = p.bg0)
                            } else {
                                Icon(
                                    imageVector = if (player.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                    contentDescription = if (player.isPlaying) "Pause" else "Play",
                                    tint = p.bg0,
                                    modifier = Modifier.size(36.dp),
                                )
                            }
                        }
                        IconButton(onClick = onSkipNext, modifier = Modifier.size(48.dp)) {
                            Icon(Icons.Rounded.SkipNext, contentDescription = "Next", tint = p.tx1, modifier = Modifier.size(34.dp))
                        }
                        IconButton(onClick = onCycleRepeat) {
                            Icon(
                                imageVector = if (player.repeatMode == RepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                                contentDescription = "Repeat",
                                tint = if (player.repeatMode != RepeatMode.OFF) p.accent2 else p.tx3,
                                modifier = Modifier.size(24.dp),
                            )
                        }
                    }
                }

                1 -> {
                    // Synced Lyrics panel
                    val lyrics = ui.lyrics
                    val listState = rememberLazyListState()
                    val activeIdx = remember(lyrics.lines, player.positionMs) {
                        LyricsRepository.activeLineIndex(lyrics.lines, player.positionMs)
                    }
                    LaunchedEffect(activeIdx) {
                        if (activeIdx >= 0 && activeIdx < lyrics.lines.size) {
                            listState.animateScrollToItem((activeIdx - 2).coerceAtLeast(0))
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            if (lyrics.source.isNotBlank()) "Synced via ${lyrics.source}" else "Lyrics",
                            color = p.tx2,
                            style = MaterialTheme.typography.labelMedium,
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(onClick = { onReloadLyrics(track) }) {
                            Icon(Icons.Rounded.Refresh, contentDescription = "Reload lyrics", tint = p.accent2)
                        }
                    }

                    Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                        when {
                            lyrics.loading -> {
                                Column(
                                    modifier = Modifier.align(Alignment.Center),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    CircularProgressIndicator(color = p.accent2)
                                    Spacer(Modifier.height(10.dp))
                                    Text("Searching LRCLIB…", color = p.tx2)
                                }
                            }
                            lyrics.lines.isNotEmpty() -> {
                                LazyColumn(
                                    state = listState,
                                    contentPadding = PaddingValues(vertical = 24.dp),
                                    verticalArrangement = Arrangement.spacedBy(14.dp),
                                ) {
                                    itemsIndexed(lyrics.lines) { idx, line ->
                                        val isCurrent = idx == activeIdx
                                        Text(
                                            text = line.text,
                                            color = if (isCurrent) p.tx1 else p.tx3,
                                            fontSize = if (isCurrent) 20.sp else 16.sp,
                                            fontWeight = if (isCurrent) FontWeight.ExtraBold else FontWeight.Medium,
                                            lineHeight = if (isCurrent) 28.sp else 23.sp,
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .clip(RoundedCornerShape(10.dp))
                                                .clickable { onSeekTo(line.timeMs) }
                                                .padding(horizontal = 6.dp, vertical = 4.dp),
                                        )
                                    }
                                }
                            }
                            lyrics.plainText.isNotBlank() -> {
                                LazyColumn(contentPadding = PaddingValues(vertical = 16.dp)) {
                                    item {
                                        Text(
                                            lyrics.plainText,
                                            color = p.tx1,
                                            style = MaterialTheme.typography.bodyMedium.copy(fontSize = 15.sp, lineHeight = 24.sp),
                                        )
                                    }
                                }
                            }
                            else -> {
                                Column(
                                    modifier = Modifier.align(Alignment.Center).padding(24.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Icon(Icons.Rounded.Lyrics, contentDescription = null, tint = p.tx3, modifier = Modifier.size(40.dp))
                                    Spacer(Modifier.height(10.dp))
                                    Text(
                                        lyrics.statusMessage.ifBlank { "No lyrics available for this track." },
                                        color = p.tx2,
                                        textAlign = TextAlign.Center,
                                    )
                                    Spacer(Modifier.height(12.dp))
                                    ActionPill(
                                        label = "Retry",
                                        icon = Icons.Rounded.Refresh,
                                        primary = false,
                                        onClick = { onReloadLyrics(track) },
                                    )
                                }
                            }
                        }
                    }
                }

                else -> {
                    // Up Next Queue panel
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(bottom = 24.dp),
                    ) {
                        itemsIndexed(player.queue, key = { i, tr -> "q:${tr.path}#$i" }) { index, item ->
                            val isCurrent = index == player.currentIndex
                            val shape = RoundedCornerShape(12.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 3.dp)
                                    .clip(shape)
                                    .background(if (isCurrent) p.accent.copy(alpha = 0.22f) else p.bg1.copy(alpha = 0.65f))
                                    .border(1.dp, if (isCurrent) p.accent2 else p.border, shape)
                                    .clickable { onJumpQueue(index) }
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                TrackArtwork(artworkUri = item.artworkUri, size = 42.dp, cornerRadius = 8.dp)
                                Spacer(Modifier.width(10.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(item.displayTitle, color = if (isCurrent) p.accent2 else p.tx1, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(item.displayArtist, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                                if (!isCurrent) {
                                    IconButton(onClick = { onRemoveQueue(index) }, modifier = Modifier.size(32.dp)) {
                                        Icon(Icons.Rounded.Close, contentDescription = "Remove", tint = p.tx3, modifier = Modifier.size(18.dp))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
