package com.oniolivvs.musicplayer.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Block
import androidx.compose.material.icons.rounded.CloudDone
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Queue
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.SubcomposeAsyncImage
import com.oniolivvs.musicplayer.model.DownloadProgress
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.formatDuration
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@Composable
fun BlurredArtworkBackdrop(
    artworkUri: String?,
    enabled: Boolean,
    customWallpaperPath: String = "",
    blurRadius: Int = 18,
    dimPercent: Int = 45,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val effectiveSource = when {
        customWallpaperPath.isNotBlank() -> java.io.File(customWallpaperPath)
        enabled && !artworkUri.isNullOrBlank() -> artworkUri
        else -> null
    }
    val blurDp = (blurRadius.coerceIn(0, 40) * 1.4f + 8f).dp
    val dimAlpha = (dimPercent.coerceIn(0, 90) / 100f).coerceIn(0.25f, 0.92f)
    Box(modifier = modifier.fillMaxSize().background(p.bg0)) {
        if (effectiveSource != null) {
            SubcomposeAsyncImage(
                model = effectiveSource,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .fillMaxSize()
                    .blur(blurDp)
                    .alpha((1f - dimAlpha * 0.65f).coerceIn(0.18f, 0.60f)),
            )
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            colors = listOf(
                                p.bg0.copy(alpha = (dimAlpha + 0.12f).coerceAtMost(0.92f)),
                                p.bg0.copy(alpha = (dimAlpha + 0.34f).coerceAtMost(0.95f)),
                                p.bg0.copy(alpha = 0.97f),
                            )
                        )
                    )
            )
        } else {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.radialGradient(
                            colors = listOf(
                                p.accent.copy(alpha = 0.14f),
                                p.bg0,
                            )
                        )
                    )
            )
        }
    }
}

@Composable
fun TrackArtwork(
    artworkUri: String?,
    size: Dp,
    cornerRadius: Dp = 10.dp,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(cornerRadius)
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(
                Brush.linearGradient(
                    listOf(p.bg2, p.accent.copy(alpha = 0.25f))
                )
            )
            .border(1.dp, p.border, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (!artworkUri.isNullOrBlank()) {
            SubcomposeAsyncImage(
                model = artworkUri,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
                error = {
                    Icon(
                        imageVector = Icons.Rounded.MusicNote,
                        contentDescription = null,
                        tint = p.accent2,
                        modifier = Modifier.size(size * 0.45f),
                    )
                },
            )
        } else {
            Icon(
                imageVector = Icons.Rounded.MusicNote,
                contentDescription = null,
                tint = p.accent2,
                modifier = Modifier.size(size * 0.45f),
            )
        }
    }
}

@Composable
fun TrackRow(
    track: Track,
    isPlaying: Boolean,
    isFavorite: Boolean,
    compact: Boolean = false,
    downloadProgress: DownloadProgress? = null,
    onClick: () -> Unit,
    onToggleFavorite: () -> Unit,
    onMoreClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(12.dp)
    val artSize = if (compact) 38.dp else 48.dp
    val rowVPad = if (compact) 5.dp else 8.dp
    val bg = if (isPlaying) p.accent.copy(alpha = 0.16f) else Color.Transparent
    val borderCol = if (isPlaying) p.accent.copy(alpha = 0.45f) else Color.Transparent

    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 2.dp)
            .clip(shape)
            .background(bg)
            .border(1.dp, borderCol, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = rowVPad),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TrackArtwork(artworkUri = track.artworkUri, size = artSize, cornerRadius = 10.dp)
        Spacer(Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.displayTitle,
                color = if (isPlaying) p.accent2 else p.tx1,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (track.localFile.isNotBlank()) {
                    Icon(
                        imageVector = Icons.Rounded.CloudDone,
                        contentDescription = "Offline",
                        tint = p.good,
                        modifier = Modifier.size(13.dp),
                    )
                    Spacer(Modifier.width(4.dp))
                }
                Text(
                    text = buildString {
                        append(track.displayArtist)
                        if (track.durationSecs > 0) {
                            append(" · ")
                            append(formatDuration(track.durationSecs))
                        }
                    },
                    color = p.tx2,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (downloadProgress != null && !downloadProgress.done && downloadProgress.error == null) {
                Spacer(Modifier.height(4.dp))
                LinearProgressIndicator(
                    progress = { downloadProgress.fraction.coerceIn(0f, 1f) },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(3.dp)
                        .clip(CircleShape),
                    color = p.accent2,
                    trackColor = p.bg3,
                )
            }
        }
        IconButton(onClick = onToggleFavorite, modifier = Modifier.size(36.dp)) {
            Icon(
                imageVector = if (isFavorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                contentDescription = "Favorite",
                tint = if (isFavorite) p.accent2 else p.tx3,
                modifier = Modifier.size(20.dp),
            )
        }
        IconButton(onClick = onMoreClick, modifier = Modifier.size(36.dp)) {
            Icon(
                imageVector = Icons.Rounded.MoreVert,
                contentDescription = "Options",
                tint = p.tx2,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

@Composable
fun QuickPickCard(
    track: Track,
    isPlaying: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = Modifier
            .width(216.dp)
            .clip(shape)
            .background(if (isPlaying) p.accent.copy(alpha = 0.20f) else p.bg2.copy(alpha = 0.84f))
            .border(1.dp, if (isPlaying) p.accent else p.border, shape)
            .clickable(onClick = onClick)
            .padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TrackArtwork(artworkUri = track.artworkUri, size = 46.dp, cornerRadius = 9.dp)
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.displayTitle,
                color = if (isPlaying) p.accent2 else p.tx1,
                style = MaterialTheme.typography.titleMedium.copy(fontSize = 13.5.sp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                text = track.displayArtist,
                color = p.tx2,
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun MiniPlayerBar(
    playerState: PlayerUiState,
    onExpand: () -> Unit,
    onTogglePlay: () -> Unit,
    onSkipNext: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val track = playerState.currentTrack ?: return
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(16.dp)
    val frac = if (playerState.durationMs > 0L) {
        (playerState.positionMs.toFloat() / playerState.durationMs.toFloat()).coerceIn(0f, 1f)
    } else 0f

    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 10.dp, vertical = 6.dp)
            .clip(shape)
            .background(p.bg1.copy(alpha = 0.98f))
            .border(1.dp, p.borderStrong, shape)
            .clickable(onClick = onExpand),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackArtwork(artworkUri = track.artworkUri, size = 44.dp, cornerRadius = 9.dp)
            Spacer(Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.displayTitle,
                    color = p.tx1,
                    style = MaterialTheme.typography.titleMedium.copy(fontSize = 14.sp),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = track.displayArtist,
                    color = p.tx2,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (playerState.isBuffering) {
                CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    strokeWidth = 2.2.dp,
                    color = p.accent2,
                )
                Spacer(Modifier.width(8.dp))
            } else {
                IconButton(onClick = onTogglePlay, modifier = Modifier.size(40.dp)) {
                    Icon(
                        imageVector = if (playerState.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = if (playerState.isPlaying) "Pause" else "Play",
                        tint = p.tx1,
                        modifier = Modifier.size(28.dp),
                    )
                }
            }
            IconButton(onClick = onSkipNext, modifier = Modifier.size(38.dp)) {
                Icon(
                    imageVector = Icons.Rounded.SkipNext,
                    contentDescription = "Next",
                    tint = p.tx1,
                    modifier = Modifier.size(24.dp),
                )
            }
        }
        LinearProgressIndicator(
            progress = { frac },
            modifier = Modifier
                .fillMaxWidth()
                .height(2.5.dp),
            color = p.accent2,
            trackColor = p.bg3,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackOptionsSheet(
    track: Track,
    isFavorite: Boolean,
    isBlocked: Boolean = false,
    onDismiss: () -> Unit,
    onPlayNow: () -> Unit,
    onPlayNext: () -> Unit,
    onAddToQueue: () -> Unit = {},
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onFindAlternative: () -> Unit = {},
    onDownloadOffline: (() -> Unit)?,
    onDeleteOffline: (() -> Unit)? = null,
    onShowLyrics: () -> Unit,
    onToggleBlock: () -> Unit = {},
) {
    val p = LocalMusicPalette.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = p.bg1,
        contentColor = p.tx1,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TrackArtwork(artworkUri = track.artworkUri, size = 48.dp, cornerRadius = 10.dp)
                Spacer(Modifier.width(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(track.displayTitle, style = MaterialTheme.typography.titleMedium, color = p.tx1, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(track.displayArtist, style = MaterialTheme.typography.bodySmall, color = p.tx2, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            Spacer(Modifier.height(12.dp))
            HorizontalDivider(color = p.border)
            Spacer(Modifier.height(6.dp))
            SheetActionRow(Icons.Rounded.PlayArrow, "Play now") { onDismiss(); onPlayNow() }
            SheetActionRow(Icons.AutoMirrored.Rounded.QueueMusic, "Play next") { onDismiss(); onPlayNext() }
            SheetActionRow(Icons.Rounded.Queue, "Add to queue") { onDismiss(); onAddToQueue() }
            SheetActionRow(
                if (isFavorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                if (isFavorite) "Remove from favorites" else "Add to favorites",
            ) { onDismiss(); onToggleFavorite() }
            SheetActionRow(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to playlist") { onDismiss(); onAddToPlaylist() }
            SheetActionRow(Icons.Rounded.SwapHoriz, "Find alternative source") { onDismiss(); onFindAlternative() }
            if (onDownloadOffline != null) {
                SheetActionRow(Icons.Rounded.Download, "Download offline (.m4a)") { onDismiss(); onDownloadOffline() }
            }
            if (onDeleteOffline != null) {
                SheetActionRow(Icons.Rounded.DeleteOutline, "Delete offline file") { onDismiss(); onDeleteOffline() }
            }
            SheetActionRow(Icons.Rounded.Lyrics, "Lyrics") { onDismiss(); onShowLyrics() }
            SheetActionRow(Icons.Rounded.Block, if (isBlocked) "Unblock / show track" else "Hide / block track") {
                onDismiss()
                onToggleBlock()
            }
            Spacer(Modifier.height(20.dp))
        }
    }
}

@Composable
private fun SheetActionRow(icon: ImageVector, label: String, onClick: () -> Unit) {
    val p = LocalMusicPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = p.accent2, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(14.dp))
        Text(label, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold), color = p.tx1)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddToPlaylistSheet(
    playlists: List<Playlist>,
    onDismiss: () -> Unit,
    onSelectPlaylist: (Playlist) -> Unit,
    onCreateNew: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = p.bg1,
        contentColor = p.tx1,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 8.dp),
        ) {
            Text("Add to playlist", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Spacer(Modifier.height(10.dp))
            SheetActionRow(Icons.Rounded.Add, "New playlist…") { onDismiss(); onCreateNew() }
            HorizontalDivider(color = p.border, modifier = Modifier.padding(vertical = 4.dp))
            if (playlists.isEmpty()) {
                Text(
                    "No playlists yet — create your first one above.",
                    color = p.tx3,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(12.dp),
                )
            } else {
                for (pl in playlists) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .clickable { onSelectPlaylist(pl); onDismiss() }
                            .padding(horizontal = 10.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(Icons.AutoMirrored.Rounded.QueueMusic, contentDescription = null, tint = p.tx2, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(12.dp))
                        Text(pl.name, color = p.tx1, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        Text(
                            "${pl.paths.size}",
                            color = p.tx3,
                            fontFamily = JetBrainsMonoFamily,
                            fontSize = 12.sp,
                        )
                    }
                }
            }
            Spacer(Modifier.height(20.dp))
        }
    }
}

@Composable
fun CreatePlaylistDialog(
    initialName: String = "",
    title: String = "New playlist",
    confirmLabel: String = "Create",
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    val p = LocalMusicPalette.current
    var text by remember { mutableStateOf(initialName) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = p.bg1,
        titleContentColor = p.tx1,
        textContentColor = p.tx2,
        title = { Text(title, style = MaterialTheme.typography.headlineSmall) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                singleLine = true,
                placeholder = { Text("Playlist name") },
                modifier = Modifier.fillMaxWidth(),
            )
        },
        confirmButton = {
            TextButton(
                onClick = {
                    if (text.trim().isNotEmpty()) {
                        onConfirm(text.trim())
                        onDismiss()
                    }
                },
            ) { Text(confirmLabel, color = p.accent2) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel", color = p.tx2) }
        },
    )
}
