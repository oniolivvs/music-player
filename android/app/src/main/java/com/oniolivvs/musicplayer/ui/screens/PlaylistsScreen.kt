package com.oniolivvs.musicplayer.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.MergeType
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.NotificationsActive
import androidx.compose.material.icons.rounded.NotificationsNone
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.normKey
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.CreatePlaylistDialog
import com.oniolivvs.musicplayer.ui.components.TrackArtwork
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@Composable
fun PlaylistsScreen(
    ui: MainUiState,
    player: PlayerUiState,
    onSelectPlaylist: (String?) -> Unit,
    onCreatePlaylist: (String) -> Unit,
    onRenamePlaylist: (String, String) -> Unit,
    onDeletePlaylist: (String) -> Unit,
    onMoveTrack: (String, Int, Int) -> Unit,
    onRemoveTrack: (String, Int) -> Unit,
    onPlayTracks: (List<Track>, Int, Boolean) -> Unit,
    onOpenImport: () -> Unit = {},
    onOpenMergePlaylists: () -> Unit = {},
    onToggleFollow: (com.oniolivvs.musicplayer.model.Playlist) -> Unit = {},
    onCheckFollowedNow: () -> Unit = {},
    onDownloadPlaylistOffline: (String) -> Unit = {},
    onTogglePlaylistFavorite: (String, Track) -> Unit = { _, _ -> },
) {
    val p = LocalMusicPalette.current
    val idx = ui.trackIndex
    var showCreate by remember { mutableStateOf(false) }
    var renameTarget by remember { mutableStateOf<Pair<String, String>?>(null) }

    val selectedId = ui.selectedPlaylistId
    if (selectedId != null) {
        val isFavSmart = selectedId == "__favorites__"
        val isRecentSmart = selectedId == "__recent__"
        val playlist = ui.playlists.firstOrNull { it.id == selectedId }

        val title = when {
            isFavSmart -> "Favorites"
            isRecentSmart -> "Recently Played"
            playlist != null -> playlist.name
            else -> "Playlist"
        }
        val tracks: List<Track> = when {
            isFavSmart -> ui.favorites.global.mapNotNull { idx[normKey(it)] }
            isRecentSmart -> ui.history.mapNotNull { idx[normKey(it.path)] }.distinctBy { normKey(it.path) }
            playlist != null -> playlist.paths.mapNotNull { path ->
                idx[normKey(path)] ?: if (path.startsWith("yt:")) {
                    Track(path = path, title = path.removePrefix("yt:"))
                } else null
            }
            else -> emptyList()
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = 12.dp, bottom = 148.dp),
        ) {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = { onSelectPlaylist(null) }) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back", tint = p.tx1)
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(title, style = MaterialTheme.typography.headlineSmall, color = p.tx1, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text("${tracks.size} tracks", style = MaterialTheme.typography.bodySmall, color = p.tx2)
                    }
                    if (playlist != null) {
                        val followed = ui.isPlaylistFollowed(playlist.id, playlist.sourceUrl)
                        if (!playlist.sourceUrl.isNullOrBlank() && playlist.sourceUrl.contains("youtube", ignoreCase = true)) {
                            IconButton(onClick = { onToggleFollow(playlist) }) {
                                Icon(
                                    imageVector = if (followed) Icons.Rounded.NotificationsActive else Icons.Rounded.NotificationsNone,
                                    contentDescription = if (followed) "Unfollow" else "Follow",
                                    tint = if (followed) p.accent2 else p.tx2,
                                )
                            }
                        }
                        IconButton(onClick = { renameTarget = playlist.id to playlist.name }) {
                            Icon(Icons.Rounded.Edit, contentDescription = "Rename", tint = p.tx2)
                        }
                        IconButton(onClick = { onDeletePlaylist(playlist.id) }) {
                            Icon(Icons.Rounded.DeleteOutline, contentDescription = "Delete", tint = p.bad)
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
            }

            if (tracks.isNotEmpty()) {
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        ActionPill(
                            label = "Play",
                            icon = Icons.Rounded.PlayArrow,
                            primary = true,
                            modifier = Modifier.weight(1f),
                            onClick = { onPlayTracks(tracks, 0, false) },
                        )
                        ActionPill(
                            label = "Shuffle",
                            icon = Icons.Rounded.Shuffle,
                            primary = false,
                            modifier = Modifier.weight(1f),
                            onClick = { onPlayTracks(tracks, 0, true) },
                        )
                        if (playlist != null && tracks.any { it.videoId != null && it.localFile.isBlank() }) {
                            ActionPill(
                                label = "Offline",
                                icon = Icons.Rounded.Download,
                                primary = false,
                                onClick = { onDownloadPlaylistOffline(playlist.id) },
                            )
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                }
            }

            if (tracks.isEmpty()) {
                item {
                    Text(
                        "No tracks in this playlist yet.",
                        color = p.tx3,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 32.dp),
                    )
                }
            } else {
                itemsIndexed(tracks, key = { i, tr -> "plitem:${tr.path}#$i" }) { i, tr ->
                    val isPlaying = player.currentTrack?.path == tr.path
                    val shape = RoundedCornerShape(12.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 2.dp)
                            .clip(shape)
                            .background(if (isPlaying) p.accent.copy(alpha = 0.16f) else p.bg1.copy(alpha = 0.65f))
                            .border(1.dp, if (isPlaying) p.accent else p.border, shape)
                            .clickable { onPlayTracks(tracks, i, false) }
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(artworkUri = tr.artworkUri, size = 44.dp, cornerRadius = 8.dp)
                        Spacer(Modifier.width(10.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(tr.displayTitle, color = if (isPlaying) p.accent2 else p.tx1, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(tr.displayArtist, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        if (playlist != null) {
                            val plFav = ui.favorites.isFavoriteInPlaylist(playlist.id, tr.path)
                            IconButton(onClick = { onTogglePlaylistFavorite(playlist.id, tr) }, modifier = Modifier.size(30.dp)) {
                                Icon(
                                    imageVector = if (plFav) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                    contentDescription = "Playlist favorite",
                                    tint = if (plFav) p.accent2 else p.tx3,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                            if (i > 0) {
                                IconButton(onClick = { onMoveTrack(playlist.id, i, i - 1) }, modifier = Modifier.size(30.dp)) {
                                    Icon(Icons.Rounded.ArrowUpward, contentDescription = "Move up", tint = p.tx3, modifier = Modifier.size(16.dp))
                                }
                            }
                            if (i < tracks.lastIndex) {
                                IconButton(onClick = { onMoveTrack(playlist.id, i, i + 1) }, modifier = Modifier.size(30.dp)) {
                                    Icon(Icons.Rounded.ArrowDownward, contentDescription = "Move down", tint = p.tx3, modifier = Modifier.size(16.dp))
                                }
                            }
                            IconButton(onClick = { onRemoveTrack(playlist.id, i) }, modifier = Modifier.size(30.dp)) {
                                Icon(Icons.Rounded.DeleteOutline, contentDescription = "Remove", tint = p.bad.copy(alpha = 0.85f), modifier = Modifier.size(17.dp))
                            }
                        }
                    }
                }
            }
        }
    } else {
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = 12.dp, bottom = 148.dp),
        ) {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Playlists", style = MaterialTheme.typography.headlineLarge, color = p.tx1)
                        Text(
                            "${ui.playlists.size} playlists" + if (ui.follows.isNotEmpty()) " · ${ui.follows.size} followed" else "",
                            style = MaterialTheme.typography.bodySmall,
                            color = p.tx2,
                        )
                    }
                    if (ui.follows.isNotEmpty()) {
                        IconButton(onClick = onCheckFollowedNow) {
                            if (ui.followChecking) {
                                CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp, color = p.accent2)
                            } else {
                                Icon(Icons.Rounded.Sync, contentDescription = "Sync followed playlists", tint = p.tx2)
                            }
                        }
                    }
                    if (ui.playlists.size >= 2) {
                        IconButton(onClick = onOpenMergePlaylists) {
                            Icon(Icons.AutoMirrored.Rounded.MergeType, contentDescription = "Combine playlists", tint = p.accent2)
                        }
                    }
                    IconButton(onClick = onOpenImport) {
                        Icon(Icons.Rounded.FileUpload, contentDescription = "Import Spotify / YouTube", tint = p.accent2)
                    }
                    ActionPill(
                        label = "New",
                        icon = Icons.Rounded.Add,
                        primary = true,
                        onClick = { showCreate = true },
                    )
                }
                Spacer(Modifier.height(14.dp))
            }

            // Smart collections: Favorites + Recently Played
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SmartCollectionCard(
                        title = "Favorites",
                        subtitle = "${ui.favorites.global.size} tracks",
                        icon = Icons.Rounded.Favorite,
                        modifier = Modifier.weight(1f),
                        onClick = { onSelectPlaylist("__favorites__") },
                    )
                    SmartCollectionCard(
                        title = "Recent",
                        subtitle = "${ui.history.size} played",
                        icon = Icons.Rounded.History,
                        modifier = Modifier.weight(1f),
                        onClick = { onSelectPlaylist("__recent__") },
                    )
                }
                Spacer(Modifier.height(16.dp))
            }

            if (ui.playlists.isEmpty()) {
                item {
                    Text(
                        "Create a playlist or import one from YouTube (or sync from Music Player PC in Settings).",
                        color = p.tx2,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 18.dp, vertical = 20.dp),
                    )
                }
            } else {
                items(ui.playlists, key = { it.id }) { pl ->
                    val coverArt = pl.paths.firstNotNullOfOrNull { idx[normKey(it)]?.artworkUri }
                    val shape = RoundedCornerShape(14.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 4.dp)
                            .clip(shape)
                            .background(p.bg1.copy(alpha = 0.82f))
                            .border(1.dp, p.border, shape)
                            .clickable { onSelectPlaylist(pl.id) }
                            .padding(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TrackArtwork(artworkUri = coverArt, size = 54.dp, cornerRadius = 10.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(pl.name, color = p.tx1, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            val followed = ui.isPlaylistFollowed(pl.id, pl.sourceUrl)
                            val srcLabel = when {
                                followed -> " · Followed"
                                pl.sourceUrl?.contains("spotify", ignoreCase = true) == true -> " · Spotify"
                                !pl.sourceUrl.isNullOrBlank() -> " · YouTube"
                                else -> ""
                            }
                            Text(
                                "${pl.paths.size} tracks$srcLabel",
                                color = if (followed) p.accent2 else p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        Icon(Icons.AutoMirrored.Rounded.QueueMusic, contentDescription = null, tint = p.tx3)
                    }
                }
            }
        }
    }

    if (showCreate) {
        CreatePlaylistDialog(
            onDismiss = { showCreate = false },
            onConfirm = { name -> onCreatePlaylist(name) },
        )
    }

    renameTarget?.let { (id, currentName) ->
        CreatePlaylistDialog(
            initialName = currentName,
            title = "Rename playlist",
            confirmLabel = "Save",
            onDismiss = { renameTarget = null },
            onConfirm = { name -> onRenamePlaylist(id, name) },
        )
    }
}

@Composable
private fun SmartCollectionCard(
    title: String,
    subtitle: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier = modifier
            .clip(shape)
            .background(p.bg2.copy(alpha = 0.85f))
            .border(1.dp, p.borderStrong, shape)
            .clickable(onClick = onClick)
            .padding(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = p.accent2, modifier = Modifier.size(26.dp))
        Spacer(Modifier.width(10.dp))
        Column {
            Text(title, color = p.tx1, style = MaterialTheme.typography.titleMedium)
            Text(subtitle, color = p.tx2, style = MaterialTheme.typography.bodySmall)
        }
    }
}
