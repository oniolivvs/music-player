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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.model.SortMode
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.QuickPickCard
import com.oniolivvs.musicplayer.ui.components.TrackRow
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@Composable
fun LibraryScreen(
    ui: MainUiState,
    player: PlayerUiState,
    hasAudioPermission: Boolean,
    onRequestPermission: () -> Unit,
    onQueryChange: (String) -> Unit,
    onSortChange: (SortMode) -> Unit,
    onToggleFavoritesOnly: () -> Unit,
    onToggleRecentOnly: () -> Unit,
    onOpenImport: () -> Unit,
    onRescan: () -> Unit,
    onPlayTracks: (List<Track>, Int, Boolean) -> Unit,
    onToggleFavorite: (Track) -> Unit,
    onTrackOptions: (Track) -> Unit,
    onOpenYouTube: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val tracks = ui.filteredLibrary
    val quickPicks = ui.quickPicks
    val currentPath = player.currentTrack?.path

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 12.dp, bottom = 148.dp),
    ) {
        // Header + actions
        item {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("Library", style = MaterialTheme.typography.headlineLarge, color = p.tx1)
                    Text(
                        "${ui.allTracks.size} tracks · ${ui.localTracks.size} offline",
                        style = MaterialTheme.typography.bodySmall,
                        color = p.tx2,
                    )
                }
                IconButton(onClick = onOpenImport) {
                    Icon(Icons.Rounded.FileUpload, contentDescription = "Import YouTube or Spotify", tint = p.accent2)
                }
                IconButton(onClick = onRescan) {
                    if (ui.scanningLibrary) {
                        CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp, color = p.accent2)
                    } else {
                        Icon(Icons.Rounded.Refresh, contentDescription = "Rescan", tint = p.tx2)
                    }
                }
            }
            Spacer(Modifier.height(10.dp))
        }

        // Search bar
        item {
            val shape = RoundedCornerShape(14.dp)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clip(shape)
                    .background(p.bg1.copy(alpha = 0.85f))
                    .border(1.dp, p.borderStrong, shape)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Search, contentDescription = null, tint = p.tx3, modifier = Modifier.size(19.dp))
                Spacer(Modifier.width(8.dp))
                Box(modifier = Modifier.weight(1f)) {
                    if (ui.libraryQuery.isEmpty()) {
                        Text("Search local & saved tracks…", color = p.tx3, style = MaterialTheme.typography.bodyMedium)
                    }
                    BasicTextField(
                        value = ui.libraryQuery,
                        onValueChange = onQueryChange,
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.tx1),
                        cursorBrush = SolidColor(p.accent2),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (ui.libraryQuery.isNotEmpty()) {
                    Icon(
                        Icons.Rounded.Close,
                        contentDescription = "Clear",
                        tint = p.tx3,
                        modifier = Modifier
                            .size(18.dp)
                            .clickable { onQueryChange("") },
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
        }

        // Permission banner if local device audio permission not yet granted
        if (!hasAudioPermission) {
            item {
                val shape = RoundedCornerShape(14.dp)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 4.dp)
                        .clip(shape)
                        .background(p.accent.copy(alpha = 0.16f))
                        .border(1.dp, p.accent.copy(alpha = 0.5f), shape)
                        .clickable(onClick = onRequestPermission)
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.LibraryMusic, contentDescription = null, tint = p.accent2, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Scan device music", style = MaterialTheme.typography.titleMedium, color = p.tx1)
                        Text(
                            "Grant audio access to load MP3, M4A & FLAC files on this phone.",
                            style = MaterialTheme.typography.bodySmall,
                            color = p.tx2,
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
            }
        }

        // Play & Shuffle primary pill buttons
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
                }
                Spacer(Modifier.height(14.dp))
            }
        }

        // Quick Picks horizontal rail
        if (quickPicks.isNotEmpty() && ui.libraryQuery.isBlank()) {
            item {
                Text(
                    "Quick Picks",
                    style = MaterialTheme.typography.titleMedium,
                    color = p.tx1,
                    modifier = Modifier.padding(horizontal = 16.dp),
                )
                Spacer(Modifier.height(8.dp))
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    items(quickPicks, key = { "qp:${it.path}" }) { tr ->
                        QuickPickCard(
                            track = tr,
                            isPlaying = tr.path == currentPath,
                            onClick = {
                                val idx = quickPicks.indexOfFirst { it.path == tr.path }.coerceAtLeast(0)
                                onPlayTracks(quickPicks, idx, false)
                            },
                        )
                    }
                }
                Spacer(Modifier.height(14.dp))
            }
        }

        // Filter & Sort chips
        item {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item {
                    FilterChipPill(
                        label = "Favorites",
                        selected = ui.favoritesOnly,
                        leadingIcon = if (ui.favoritesOnly) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        onClick = onToggleFavoritesOnly,
                    )
                }
                item {
                    FilterChipPill(
                        label = "Recent",
                        selected = ui.recentOnly,
                        leadingIcon = Icons.Rounded.History,
                        onClick = onToggleRecentOnly,
                    )
                }
                items(SortMode.entries) { mode ->
                    FilterChipPill(
                        label = mode.label,
                        selected = ui.sortMode == mode,
                        onClick = { onSortChange(mode) },
                    )
                }
            }
            Spacer(Modifier.height(10.dp))
        }

        // Tracklist or Empty State
        if (tracks.isEmpty()) {
            item {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 28.dp, vertical = 40.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Icon(Icons.Rounded.LibraryMusic, contentDescription = null, tint = p.tx3, modifier = Modifier.size(44.dp))
                    Spacer(Modifier.height(10.dp))
                    Text(
                        if (ui.libraryQuery.isNotBlank()) "No tracks match \"${ui.libraryQuery}\""
                        else "Your library is ready",
                        style = MaterialTheme.typography.titleMedium,
                        color = p.tx1,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Search & stream any track on YouTube, download offline, or sync your PC library via GitHub Gist.",
                        style = MaterialTheme.typography.bodySmall,
                        color = p.tx2,
                    )
                    Spacer(Modifier.height(14.dp))
                    ActionPill(
                        label = "Explore YouTube",
                        icon = Icons.Rounded.Search,
                        primary = true,
                        onClick = onOpenYouTube,
                    )
                }
            }
        } else {
            itemsIndexed(tracks, key = { idx, tr -> "${tr.path}#$idx" }) { index, track ->
                val dl = track.videoId?.let { ui.downloads[it] }
                TrackRow(
                    track = track,
                    isPlaying = track.path == currentPath,
                    isFavorite = ui.favorites.isFavorite(track.path),
                    compact = ui.settings.compactRows,
                    downloadProgress = dl,
                    onClick = { onPlayTracks(tracks, index, false) },
                    onToggleFavorite = { onToggleFavorite(track) },
                    onMoreClick = { onTrackOptions(track) },
                )
            }
        }
    }
}

@Composable
fun ActionPill(
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    primary: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(12.dp)
    val bg = if (primary) p.accent else p.bg2.copy(alpha = 0.88f)
    val fg = if (primary) Color(0xFF0A0B0F) else p.tx1
    val bd = if (primary) p.accent2.copy(alpha = 0.6f) else p.borderStrong

    Row(
        modifier = modifier
            .clip(shape)
            .background(bg)
            .border(1.dp, bd, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 11.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = fg, modifier = Modifier.size(19.dp))
        Spacer(Modifier.width(7.dp))
        Text(
            label,
            color = fg,
            style = MaterialTheme.typography.titleMedium.copy(fontSize = 14.sp, fontWeight = FontWeight.Bold),
        )
    }
}

@Composable
fun FilterChipPill(
    label: String,
    selected: Boolean,
    leadingIcon: androidx.compose.ui.graphics.vector.ImageVector? = null,
    onClick: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(20.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(if (selected) p.accent.copy(alpha = 0.24f) else p.bg2.copy(alpha = 0.72f))
            .border(1.dp, if (selected) p.accent2 else p.border, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leadingIcon != null) {
            Icon(
                leadingIcon,
                contentDescription = null,
                tint = if (selected) p.accent2 else p.tx2,
                modifier = Modifier.size(15.dp),
            )
            Spacer(Modifier.width(5.dp))
        }
        Text(
            label,
            color = if (selected) p.tx1 else p.tx2,
            style = MaterialTheme.typography.labelMedium,
            fontFamily = if (label.all { it.isDigit() }) JetBrainsMonoFamily else null,
        )
    }
}
