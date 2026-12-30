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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.BookmarkAdd
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CloudDone
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.ViewList
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.model.PlaylistImportResult
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.formatDuration
import com.oniolivvs.musicplayer.model.formatViews
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.TrackArtwork
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun YouTubeScreen(
    ui: MainUiState,
    player: PlayerUiState,
    onQueryChange: (String) -> Unit,
    onSearch: (String) -> Unit,
    onPlayTracks: (List<Track>, Int) -> Unit,
    onDownloadOffline: (Track) -> Unit,
    onSaveTrack: (Track) -> Unit,
    onTrackOptions: (Track) -> Unit,
    onPreviewPlaylist: (String) -> Unit,
    onDismissPlaylistPreview: () -> Unit,
    onImportPlaylist: (PlaylistImportResult) -> Unit,
    onOpenImport: () -> Unit = {},
    onRefreshFeed: () -> Unit = {},
    onSetViewMode: (String) -> Unit = {},
) {
    val p = LocalMusicPalette.current
    val focus = LocalFocusManager.current
    var subTab by remember { mutableIntStateOf(0) } // 0 = Videos, 1 = Playlists
    val isGrid = ui.settings.ytView == "grid"

    val videos = ui.ytResults.videos
    val playlists = ui.ytResults.playlists
    val currentPath = player.currentTrack?.path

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
                    Text("YouTube", style = MaterialTheme.typography.headlineLarge, color = p.tx1)
                    Text(
                        "Feed, search, offline .m4a & Spotify/YouTube import",
                        style = MaterialTheme.typography.bodySmall,
                        color = p.tx2,
                    )
                }
                IconButton(onClick = { onSetViewMode(if (isGrid) "list" else "grid") }) {
                    Icon(
                        imageVector = if (isGrid) Icons.Rounded.ViewList else Icons.Rounded.GridView,
                        contentDescription = "Toggle Grid/List",
                        tint = p.tx2,
                    )
                }
                IconButton(onClick = onOpenImport) {
                    Icon(Icons.Rounded.FileUpload, contentDescription = "Import URL", tint = p.accent2)
                }
                IconButton(onClick = onRefreshFeed) {
                    Icon(Icons.Rounded.Refresh, contentDescription = "Refresh feed", tint = p.tx2)
                }
            }
            Spacer(Modifier.height(10.dp))
        }

        // Search bar (supports search query OR pasted YouTube video/playlist URL)
        item {
            val shape = RoundedCornerShape(14.dp)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clip(shape)
                    .background(p.bg1.copy(alpha = 0.88f))
                    .border(1.dp, p.borderStrong, shape)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Search, contentDescription = null, tint = p.accent2, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Box(modifier = Modifier.weight(1f)) {
                    if (ui.ytQuery.isEmpty()) {
                        Text(
                            "Search songs, or paste YouTube / Spotify URL…",
                            color = p.tx3,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                    BasicTextField(
                        value = ui.ytQuery,
                        onValueChange = onQueryChange,
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(color = p.tx1),
                        cursorBrush = SolidColor(p.accent2),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(
                            onSearch = {
                                focus.clearFocus()
                                onSearch(ui.ytQuery)
                            }
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (ui.ytQuery.isNotEmpty()) {
                    Icon(
                        Icons.Rounded.Close,
                        contentDescription = "Clear",
                        tint = p.tx3,
                        modifier = Modifier
                            .size(18.dp)
                            .clickable { onQueryChange("") },
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(p.accent)
                        .clickable {
                            focus.clearFocus()
                            onSearch(ui.ytQuery)
                        }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Text("Go", color = Color(0xFF0A0B0F), style = MaterialTheme.typography.labelMedium)
                }
            }
            Spacer(Modifier.height(10.dp))
        }

        // Quick search history chips
        if (ui.ytSearchHistory.isNotEmpty()) {
            item {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(ui.ytSearchHistory) { past ->
                        FilterChipPill(
                            label = past,
                            selected = ui.ytQuery.equals(past, ignoreCase = true),
                            leadingIcon = Icons.Rounded.History,
                            onClick = {
                                focus.clearFocus()
                                onSearch(past)
                            },
                        )
                    }
                }
                Spacer(Modifier.height(10.dp))
            }
        }

        // Videos / Playlists sub-tabs
        if (videos.isNotEmpty() || playlists.isNotEmpty()) {
            item {
                Row(
                    modifier = Modifier.padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilterChipPill(
                        label = "Tracks (${videos.size})",
                        selected = subTab == 0,
                        onClick = { subTab = 0 },
                    )
                    FilterChipPill(
                        label = "Playlists (${playlists.size})",
                        selected = subTab == 1,
                        onClick = { subTab = 1 },
                    )
                }
                Spacer(Modifier.height(10.dp))
            }
        }

        // Loading / Error indicator
        if (ui.ytLoading || ui.playlistPreviewLoading) {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 28.dp),
                    horizontalArrangement = Arrangement.Center,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.4.dp, color = p.accent2)
                    Spacer(Modifier.width(10.dp))
                    Text("Searching YouTube…", color = p.tx2, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }

        ui.ytError?.let { err ->
            item {
                val shape = RoundedCornerShape(12.dp)
                Text(
                    text = err,
                    color = p.bad,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 6.dp)
                        .clip(shape)
                        .background(p.bad.copy(alpha = 0.12f))
                        .border(1.dp, p.bad.copy(alpha = 0.4f), shape)
                        .padding(12.dp),
                )
            }
        }

        // Results list or YouTube Home Feed
        if (subTab == 0) {
            if (videos.isEmpty() && !ui.ytLoading) {
                if (ui.ytFeedLoading && ui.ytFeedSections.isEmpty()) {
                    item {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 28.dp),
                            horizontalArrangement = Arrangement.Center,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.2.dp, color = p.accent2)
                            Spacer(Modifier.width(10.dp))
                            Text("Loading YouTube feed…", color = p.tx2)
                        }
                    }
                } else if (ui.ytFeedSections.isNotEmpty()) {
                    for (section in ui.ytFeedSections) {
                        item(key = "feed_hdr:${section.title}") {
                            Column(modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
                                Text(section.title, style = MaterialTheme.typography.titleMedium, color = p.tx1)
                                Text(section.subtitle, style = MaterialTheme.typography.bodySmall, color = p.tx2)
                            }
                        }
                        if (isGrid) {
                            val pairs = section.tracks.chunked(2)
                            itemsIndexed(pairs, key = { i, _ -> "feed_grid:${section.title}#$i" }) { _, rowItems ->
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 14.dp, vertical = 4.dp),
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    for (tr in rowItems) {
                                        val idxInSec = section.tracks.indexOf(tr).coerceAtLeast(0)
                                        YouTubeGridCard(
                                            track = tr,
                                            active = tr.path == currentPath,
                                            modifier = Modifier.weight(1f),
                                            onClick = { onPlayTracks(section.tracks, idxInSec) },
                                            onMore = { onTrackOptions(tr) },
                                        )
                                    }
                                    if (rowItems.size == 1) Spacer(Modifier.weight(1f))
                                }
                            }
                        } else {
                            item(key = "feed_rail:${section.title}") {
                                LazyRow(
                                    contentPadding = PaddingValues(horizontal = 16.dp),
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    itemsIndexed(section.tracks, key = { i, tr -> "fr:${section.title}:${tr.path}#$i" }) { idx, tr ->
                                        YouTubeGridCard(
                                            track = tr,
                                            active = tr.path == currentPath,
                                            modifier = Modifier.width(156.dp),
                                            onClick = { onPlayTracks(section.tracks, idx) },
                                            onMore = { onTrackOptions(tr) },
                                        )
                                    }
                                }
                                Spacer(Modifier.height(10.dp))
                            }
                        }
                    }
                } else {
                    item {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 24.dp, vertical = 28.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text("Search YouTube or import Spotify / YouTube", style = MaterialTheme.typography.titleMedium, color = p.tx1)
                            Spacer(Modifier.height(10.dp))
                            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                items(listOf("25時、ナイトコードで。", "Ado", "RADWIMPS", "Mili", "Lo-fi beats")) { sug ->
                                    FilterChipPill(label = sug, selected = false, onClick = { onSearch(sug) })
                                }
                            }
                            Spacer(Modifier.height(14.dp))
                            ActionPill(
                                label = "Import Spotify / YouTube URL",
                                icon = Icons.Rounded.FileUpload,
                                primary = true,
                                onClick = onOpenImport,
                            )
                        }
                    }
                }
            } else if (isGrid) {
                val pairs = videos.chunked(2)
                itemsIndexed(pairs, key = { idx, _ -> "ytg#$idx" }) { pairIdx, rowItems ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp, vertical = 4.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        for ((offset, tr) in rowItems.withIndex()) {
                            val actualIdx = pairIdx * 2 + offset
                            YouTubeGridCard(
                                track = tr,
                                active = tr.path == currentPath,
                                modifier = Modifier.weight(1f),
                                onClick = { onPlayTracks(videos, actualIdx) },
                                onMore = { onTrackOptions(tr) },
                            )
                        }
                        if (rowItems.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
            } else {
                itemsIndexed(videos, key = { idx, tr -> "ytv:${tr.path}#$idx" }) { index, track ->
                    val dl = track.videoId?.let { ui.downloads[it] }
                    val isOffline = ui.localTracks.any { it.path == track.path && it.localFile.isNotBlank() }
                    val shape = RoundedCornerShape(14.dp)
                    val active = track.path == currentPath

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp, vertical = 4.dp)
                            .clip(shape)
                            .background(if (active) p.accent.copy(alpha = 0.16f) else p.bg1.copy(alpha = 0.78f))
                            .border(1.dp, if (active) p.accent else p.border, shape)
                            .clickable { onPlayTracks(videos, index) }
                            .padding(10.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box {
                                TrackArtwork(artworkUri = track.artworkUri, size = 60.dp, cornerRadius = 10.dp)
                                if (track.durationSecs > 0) {
                                    Text(
                                        text = formatDuration(track.durationSecs),
                                        color = Color.White,
                                        fontFamily = JetBrainsMonoFamily,
                                        fontSize = 10.sp,
                                        modifier = Modifier
                                            .align(Alignment.BottomEnd)
                                            .padding(3.dp)
                                            .clip(RoundedCornerShape(5.dp))
                                            .background(Color.Black.copy(alpha = 0.76f))
                                            .padding(horizontal = 4.dp, vertical = 1.dp),
                                    )
                                }
                            }
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = track.displayTitle,
                                    color = if (active) p.accent2 else p.tx1,
                                    style = MaterialTheme.typography.titleMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Spacer(Modifier.height(3.dp))
                                Text(
                                    text = listOf(track.displayArtist, formatViews(track.views))
                                        .filter { it.isNotBlank() }
                                        .joinToString(" · "),
                                    color = p.tx2,
                                    style = MaterialTheme.typography.bodySmall,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            IconButton(onClick = { onTrackOptions(track) }, modifier = Modifier.size(36.dp)) {
                                Icon(Icons.Rounded.MoreVert, contentDescription = "More", tint = p.tx2)
                            }
                        }

                        Spacer(Modifier.height(8.dp))
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            MiniChipBtn(
                                icon = Icons.Rounded.PlayArrow,
                                label = "Stream",
                                accent = true,
                                onClick = { onPlayTracks(videos, index) },
                            )
                            MiniChipBtn(
                                icon = if (isOffline || dl?.done == true) Icons.Rounded.CloudDone else Icons.Rounded.Download,
                                label = when {
                                    isOffline || dl?.done == true -> "Offline"
                                    dl != null && dl.error == null -> "${(dl.fraction * 100).toInt()}%"
                                    else -> "Download"
                                },
                                accent = false,
                                onClick = { if (!isOffline) onDownloadOffline(track) },
                            )
                            MiniChipBtn(
                                icon = Icons.Rounded.BookmarkAdd,
                                label = "Save",
                                accent = false,
                                onClick = { onSaveTrack(track) },
                            )
                        }

                        if (dl != null && !dl.done && dl.error == null) {
                            Spacer(Modifier.height(6.dp))
                            LinearProgressIndicator(
                                progress = { dl.fraction.coerceIn(0f, 1f) },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(3.dp)
                                    .clip(CircleShape),
                                color = p.accent2,
                                trackColor = p.bg3,
                            )
                        }
                    }
                }
            }
        } else {
            items(playlists, key = { "ytpl:${it.id}" }) { pl ->
                val shape = RoundedCornerShape(14.dp)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 4.dp)
                        .clip(shape)
                        .background(p.bg1.copy(alpha = 0.80f))
                        .border(1.dp, p.border, shape)
                        .clickable { onPreviewPlaylist(pl.url) }
                        .padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TrackArtwork(artworkUri = pl.thumbnail, size = 56.dp, cornerRadius = 10.dp)
                    Spacer(Modifier.width(12.dp))
                    Column(modifier = Modifier.weight(1f)) {
                        Text(pl.title, color = p.tx1, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(
                            listOfNotNull(
                                pl.author.takeIf { it.isNotBlank() },
                                pl.count.takeIf { it > 0 }?.let { "$it tracks" },
                            ).joinToString(" · "),
                            color = p.tx2,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, contentDescription = "Import", tint = p.accent2)
                }
            }
        }
    }

    // Playlist Import Preview Modal Sheet
    ui.playlistPreview?.let { preview ->
        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        ModalBottomSheet(
            onDismissRequest = onDismissPlaylistPreview,
            sheetState = sheetState,
            containerColor = p.bg1,
            contentColor = p.tx1,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
            ) {
                Text(preview.title, style = MaterialTheme.typography.headlineSmall, color = p.tx1, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(
                    "${preview.tracks.size} tracks" + if (preview.author.isNotBlank()) " · ${preview.author}" else "",
                    style = MaterialTheme.typography.bodySmall,
                    color = p.tx2,
                )
                Spacer(Modifier.height(12.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    ActionPill(
                        label = "Import playlist",
                        icon = Icons.AutoMirrored.Rounded.PlaylistAdd,
                        primary = true,
                        modifier = Modifier.weight(1f),
                        onClick = { onImportPlaylist(preview) },
                    )
                    ActionPill(
                        label = "Play",
                        icon = Icons.Rounded.PlayArrow,
                        primary = false,
                        modifier = Modifier.weight(1f),
                        onClick = {
                            onPlayTracks(preview.tracks, 0)
                            onDismissPlaylistPreview()
                        },
                    )
                }
                Spacer(Modifier.height(12.dp))
                HorizontalDivider(color = p.border)
                LazyColumn(modifier = Modifier.fillMaxWidth().heightIn(max = 300.dp)) {
                    itemsIndexed(preview.tracks) { i, tr ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    onPlayTracks(preview.tracks, i)
                                    onDismissPlaylistPreview()
                                }
                                .padding(vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackArtwork(artworkUri = tr.artworkUri, size = 40.dp, cornerRadius = 8.dp)
                            Spacer(Modifier.width(10.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(tr.displayTitle, color = p.tx1, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(tr.displayArtist, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }
}

@Composable
private fun MiniChipBtn(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    accent: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(10.dp)
    Row(
        modifier = Modifier
            .clip(shape)
            .background(if (accent) p.accent.copy(alpha = 0.22f) else p.bg2)
            .border(1.dp, if (accent) p.accent2.copy(alpha = 0.6f) else p.border, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = if (accent) p.accent2 else p.tx2, modifier = Modifier.size(15.dp))
        Spacer(Modifier.width(5.dp))
        Text(label, color = if (accent) p.tx1 else p.tx2, style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
private fun YouTubeGridCard(
    track: Track,
    active: Boolean,
    onClick: () -> Unit,
    onMore: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(14.dp)
    Column(
        modifier = modifier
            .clip(shape)
            .background(if (active) p.accent.copy(alpha = 0.16f) else p.bg1.copy(alpha = 0.84f))
            .border(1.dp, if (active) p.accent else p.border, shape)
            .clickable(onClick = onClick)
            .padding(8.dp),
    ) {
        Box(modifier = Modifier.fillMaxWidth()) {
            TrackArtwork(
                artworkUri = track.artworkUri,
                size = 136.dp,
                cornerRadius = 10.dp,
                modifier = Modifier.fillMaxWidth(),
            )
            if (track.durationSecs > 0L) {
                Text(
                    text = formatDuration(track.durationSecs),
                    color = Color.White,
                    fontFamily = JetBrainsMonoFamily,
                    fontSize = 10.sp,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(4.dp)
                        .clip(RoundedCornerShape(5.dp))
                        .background(Color.Black.copy(alpha = 0.78f))
                        .padding(horizontal = 5.dp, vertical = 1.dp),
                )
            }
        }
        Spacer(Modifier.height(6.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = track.displayTitle,
                    color = if (active) p.accent2 else p.tx1,
                    style = MaterialTheme.typography.titleMedium.copy(fontSize = 13.sp),
                    maxLines = 2,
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
            IconButton(onClick = onMore, modifier = Modifier.size(28.dp)) {
                Icon(Icons.Rounded.MoreVert, contentDescription = "Options", tint = p.tx3, modifier = Modifier.size(16.dp))
            }
        }
    }
}
