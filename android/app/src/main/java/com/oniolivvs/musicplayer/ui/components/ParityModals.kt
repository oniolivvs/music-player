package com.oniolivvs.musicplayer.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.model.AltPickerState
import com.oniolivvs.musicplayer.ui.PlaylistDupPromptState
import com.oniolivvs.musicplayer.model.DuplicateGroup
import com.oniolivvs.musicplayer.model.ImportProgressState
import com.oniolivvs.musicplayer.model.ImportUrlKind
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.SleepTimerMode
import com.oniolivvs.musicplayer.model.SmartDupGroup
import com.oniolivvs.musicplayer.model.SmartMatchKind
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.classifyImportUrl
import com.oniolivvs.musicplayer.model.formatBytes
import com.oniolivvs.musicplayer.model.formatDuration
import com.oniolivvs.musicplayer.ui.screens.ActionPill
import com.oniolivvs.musicplayer.ui.screens.FilterChipPill
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun UniversalImportSheet(
    playlists: List<Playlist>,
    defaultSaveLocal: Boolean,
    defaultFollow: Boolean,
    defaultAutoDownloadFollow: Boolean,
    progress: ImportProgressState,
    onDismiss: () -> Unit,
    onStartImport: (
        rawInput: String,
        customName: String,
        targetPlaylistId: String?,
        saveLocal: Boolean,
        followPlaylist: Boolean,
        autoDownloadFollow: Boolean,
    ) -> Unit,
) {
    val p = LocalMusicPalette.current
    var urlOrText by remember { mutableStateOf("") }
    var customName by remember { mutableStateOf("") }
    var targetPlaylistId by remember { mutableStateOf<String?>(null) }
    var saveLocal by remember { mutableStateOf(defaultSaveLocal) }
    var follow by remember { mutableStateOf(defaultFollow) }
    var autoDownloadFollow by remember { mutableStateOf(defaultAutoDownloadFollow) }

    val kind = remember(urlOrText) { classifyImportUrl(urlOrText) }
    val isPlaylistLike = kind == ImportUrlKind.YOUTUBE_PLAYLIST ||
        kind == ImportUrlKind.SPOTIFY ||
        kind == ImportUrlKind.TEXT_LIST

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
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Text("Import from YouTube or Spotify", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Spacer(Modifier.height(4.dp))
            Text(
                "Paste a Spotify playlist/album/track link, YouTube video/playlist/Shorts/Music link, or an 'Artist - Title' list.",
                style = MaterialTheme.typography.bodySmall,
                color = p.tx2,
            )
            Spacer(Modifier.height(10.dp))

            OutlinedTextField(
                value = urlOrText,
                onValueChange = { urlOrText = it },
                enabled = !progress.busy,
                minLines = 2,
                maxLines = 5,
                placeholder = { Text("https://open.spotify.com/playlist/… or YouTube URL") },
                modifier = Modifier.fillMaxWidth(),
            )

            if (urlOrText.isNotBlank()) {
                Spacer(Modifier.height(6.dp))
                val badgeCol = when (kind) {
                    ImportUrlKind.SPOTIFY -> p.good
                    ImportUrlKind.YOUTUBE_PLAYLIST, ImportUrlKind.YOUTUBE_VIDEO, ImportUrlKind.TEXT_LIST -> p.accent2
                    ImportUrlKind.UNKNOWN -> p.warn
                }
                Text(
                    kind.label,
                    color = badgeCol,
                    style = MaterialTheme.typography.labelMedium,
                )
            }

            Spacer(Modifier.height(10.dp))

            if (isPlaylistLike) {
                OutlinedTextField(
                    value = customName,
                    onValueChange = { customName = it },
                    enabled = !progress.busy,
                    singleLine = true,
                    label = { Text("Playlist name (optional — auto from source)") },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else if (playlists.isNotEmpty()) {
                Text("Add single track to playlist:", style = MaterialTheme.typography.labelMedium, color = p.tx2)
                Spacer(Modifier.height(6.dp))
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    FilterChipPill(
                        label = "Library only",
                        selected = targetPlaylistId == null,
                        onClick = { targetPlaylistId = null },
                    )
                    playlists.take(8).forEach { pl ->
                        FilterChipPill(
                            label = pl.name,
                            selected = targetPlaylistId == pl.id,
                            onClick = { targetPlaylistId = pl.id },
                        )
                    }
                }
            }

            Spacer(Modifier.height(10.dp))
            HorizontalDivider(color = p.border)
            Spacer(Modifier.height(6.dp))

            ModalToggleRow(
                title = "Save tracks locally (.m4a)",
                subtitle = "Download audio offline automatically after import",
                checked = saveLocal,
                enabled = !progress.busy,
                onCheckedChange = { saveLocal = it },
            )
            if (kind == ImportUrlKind.YOUTUBE_PLAYLIST) {
                ModalToggleRow(
                    title = "Follow playlist",
                    subtitle = "Check for new tracks added in the future",
                    checked = follow,
                    enabled = !progress.busy,
                    onCheckedChange = { follow = it },
                )
                if (follow) {
                    ModalToggleRow(
                        title = "Auto-download future tracks",
                        subtitle = "Save newly added tracks offline automatically",
                        checked = autoDownloadFollow,
                        enabled = !progress.busy,
                        onCheckedChange = { autoDownloadFollow = it },
                    )
                }
            }

            if (progress.status.isNotBlank()) {
                Spacer(Modifier.height(10.dp))
                if (progress.busy) {
                    LinearProgressIndicator(
                        progress = { progress.fraction.coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth().height(4.dp).clip(RoundedCornerShape(99.dp)),
                        color = p.accent2,
                        trackColor = p.bg3,
                    )
                    Spacer(Modifier.height(6.dp))
                }
                Text(
                    progress.status,
                    color = if (progress.error) p.bad else p.accent2,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Spacer(Modifier.height(14.dp))
            ActionPill(
                label = if (progress.busy) "Importing…" else "Import",
                icon = Icons.Rounded.FileUpload,
                primary = true,
                modifier = Modifier.fillMaxWidth(),
                onClick = {
                    if (!progress.busy && kind != ImportUrlKind.UNKNOWN) {
                        onStartImport(urlOrText, customName, targetPlaylistId, saveLocal, follow, autoDownloadFollow)
                    }
                },
            )
            Spacer(Modifier.height(24.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AlternativeSourceSheet(
    state: AltPickerState,
    onDismiss: () -> Unit,
    onPick: (Track) -> Unit,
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
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Text("Alternative source", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Text(
                state.sourceTitle,
                style = MaterialTheme.typography.bodySmall,
                color = p.tx2,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(10.dp))
            HorizontalDivider(color = p.border)
            Spacer(Modifier.height(8.dp))

            when {
                state.loading -> {
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp, color = p.accent2)
                        Spacer(Modifier.width(10.dp))
                        Text("Searching matching YouTube sources…", color = p.tx2)
                    }
                }
                !state.error.isNullOrBlank() -> {
                    Text(state.error, color = p.bad, modifier = Modifier.padding(vertical = 16.dp))
                }
                state.candidates.isEmpty() -> {
                    Text("No matching alternatives found.", color = p.tx3, modifier = Modifier.padding(vertical = 16.dp))
                }
                else -> {
                    LazyColumn(
                        modifier = Modifier.heightIn(max = 380.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        items(state.candidates, key = { it.path }) { cand ->
                            val shape = RoundedCornerShape(12.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(p.bg2.copy(alpha = 0.75f))
                                    .border(1.dp, p.border, shape)
                                    .clickable { onPick(cand) }
                                    .padding(10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                TrackArtwork(artworkUri = cand.artworkUri, size = 44.dp, cornerRadius = 8.dp)
                                Spacer(Modifier.width(10.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(cand.displayTitle, color = p.tx1, style = MaterialTheme.typography.titleMedium.copy(fontSize = 13.5.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(cand.displayArtist, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                                if (cand.durationSecs > 0L) {
                                    Text(
                                        formatDuration(cand.durationSecs),
                                        color = p.tx3,
                                        fontFamily = JetBrainsMonoFamily,
                                        fontSize = 11.5.sp,
                                    )
                                }
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(20.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun DuplicateCleanerSheet(
    activeTab: Int,
    loading: Boolean,
    groups: List<DuplicateGroup>,
    smartLoading: Boolean,
    smartProgressPhase: String,
    smartProgressDone: Int,
    smartProgressTotal: Int,
    smartGroups: List<SmartDupGroup>,
    playlists: List<Playlist>,
    smartScopePlaylistId: String?,
    smartIncludeAudioFp: Boolean,
    smartDeleteLocalFiles: Boolean,
    onSwitchTab: (Int) -> Unit,
    onDismiss: () -> Unit,
    onSelectKeep: (groupIndex: Int, keepIndex: Int) -> Unit,
    onDeleteDuplicates: () -> Unit,
    onSetSmartScope: (String?) -> Unit,
    onSetSmartIncludeAudioFp: (Boolean) -> Unit,
    onSetSmartDeleteLocalFiles: (Boolean) -> Unit,
    onRescanSmart: () -> Unit,
    onToggleSmartItem: (groupIndex: Int, itemIndex: Int) -> Unit,
    onToggleSmartKeepAll: (groupIndex: Int) -> Unit,
    onPreviewTrack: (String) -> Unit,
    onApplySmartCleanup: () -> Unit,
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
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Text("Anti-Duplicates Center", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChipPill(
                    label = "Exact (SHA-256)",
                    selected = activeTab == 0,
                    onClick = { onSwitchTab(0) },
                )
                FilterChipPill(
                    label = "Advanced · Same Song",
                    selected = activeTab == 1,
                    leadingIcon = Icons.Rounded.AutoAwesome,
                    onClick = { onSwitchTab(1) },
                )
            }
            Spacer(Modifier.height(10.dp))

            if (activeTab == 0) {
                when {
                    loading -> {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp),
                            horizontalArrangement = Arrangement.Center,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp, color = p.accent2)
                            Spacer(Modifier.width(10.dp))
                            Text("Hashing offline audio files…", color = p.tx2)
                        }
                    }
                    groups.isEmpty() -> {
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(Icons.Rounded.CheckCircle, contentDescription = null, tint = p.good, modifier = Modifier.size(36.dp))
                            Spacer(Modifier.height(8.dp))
                            Text("No exact duplicate audio files found!", color = p.tx1, style = MaterialTheme.typography.titleMedium)
                            Spacer(Modifier.height(4.dp))
                            Text(
                                "Switch to \"Advanced · Same Song\" to find the same song from different videos.",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                    else -> {
                        val reclaim = groups.sumOf { it.bytes * (it.paths.size - 1).coerceAtLeast(0) }
                        Text(
                            "${groups.size} duplicate group(s) · reclaimable ${formatBytes(reclaim)}",
                            color = p.tx2,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Spacer(Modifier.height(8.dp))
                        LazyColumn(
                            modifier = Modifier.heightIn(max = 320.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            itemsIndexed(groups) { gi, g ->
                                val shape = RoundedCornerShape(12.dp)
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(shape)
                                        .background(p.bg2.copy(alpha = 0.7f))
                                        .border(1.dp, p.border, shape)
                                        .padding(10.dp),
                                ) {
                                    Text(
                                        "Group ${gi + 1} · ${formatBytes(g.bytes)} each",
                                        color = p.accent2,
                                        style = MaterialTheme.typography.labelMedium,
                                    )
                                    g.paths.forEachIndexed { pi, path ->
                                        val keep = pi == g.keepIndex
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .clickable { onSelectKeep(gi, pi) }
                                                .padding(vertical = 3.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            RadioButton(
                                                selected = keep,
                                                onClick = { onSelectKeep(gi, pi) },
                                                colors = RadioButtonDefaults.colors(selectedColor = p.good),
                                            )
                                            Text(
                                                if (keep) "KEEP" else "DEL",
                                                color = if (keep) p.good else p.bad,
                                                fontFamily = JetBrainsMonoFamily,
                                                fontSize = 10.5.sp,
                                            )
                                            Spacer(Modifier.width(8.dp))
                                            Text(
                                                path.substringAfterLast('/'),
                                                color = p.tx1,
                                                style = MaterialTheme.typography.bodySmall,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(12.dp))
                        ActionPill(
                            label = "Delete Duplicates",
                            icon = Icons.Rounded.DeleteOutline,
                            primary = true,
                            modifier = Modifier.fillMaxWidth(),
                            onClick = onDeleteDuplicates,
                        )
                    }
                }
            } else {
                // ── Advanced Hybrid Same-Song Mode ──
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    FilterChipPill(
                        label = "All library",
                        selected = smartScopePlaylistId == null,
                        onClick = { onSetSmartScope(null) },
                    )
                    playlists.take(6).forEach { pl ->
                        FilterChipPill(
                            label = pl.name.take(18),
                            selected = smartScopePlaylistId == pl.id,
                            onClick = { onSetSmartScope(pl.id) },
                        )
                    }
                }
                Spacer(Modifier.height(6.dp))
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilterChipPill(
                        label = "Audio fingerprint",
                        selected = smartIncludeAudioFp,
                        leadingIcon = Icons.Rounded.GraphicEq,
                        onClick = { onSetSmartIncludeAudioFp(!smartIncludeAudioFp) },
                    )
                    ActionPill(
                        label = "Rescan",
                        icon = Icons.Rounded.Refresh,
                        primary = false,
                        onClick = onRescanSmart,
                    )
                }
                Spacer(Modifier.height(8.dp))

                when {
                    smartLoading -> {
                        val frac = if (smartProgressTotal > 0) {
                            (smartProgressDone.toFloat() / smartProgressTotal.toFloat()).coerceIn(0f, 1f)
                        } else 0f
                        val pct = (frac * 100f).toInt()
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp, color = p.accent2)
                            Spacer(Modifier.height(10.dp))
                            Text(
                                smartProgressPhase.ifBlank { "Analyzing song titles & durations…" },
                                color = p.tx1,
                                style = MaterialTheme.typography.titleSmall,
                            )
                            Spacer(Modifier.height(8.dp))
                            LinearProgressIndicator(
                                progress = { frac },
                                modifier = Modifier
                                    .fillMaxWidth(0.86f)
                                    .height(8.dp)
                                    .clip(RoundedCornerShape(4.dp)),
                                color = p.accent,
                                trackColor = p.bg2,
                            )
                            Spacer(Modifier.height(6.dp))
                            Text(
                                if (smartProgressTotal > 1) "$pct% ($smartProgressDone / $smartProgressTotal)" else "$pct%",
                                color = p.tx3,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                    smartGroups.isEmpty() -> {
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 22.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Icon(Icons.Rounded.CheckCircle, contentDescription = null, tint = p.good, modifier = Modifier.size(36.dp))
                            Spacer(Modifier.height(8.dp))
                            Text("No cross-video duplicate songs found!", color = p.tx1, style = MaterialTheme.typography.titleMedium)
                            Spacer(Modifier.height(4.dp))
                            Text(
                                "Covers, remixes, live, nightcore & instrumentals are kept separate.",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                    else -> {
                        val selectedCount = smartGroups.sumOf { g -> g.items.count { it.remove } }
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            FilterChipPill(
                                label = "Delete files + playlists",
                                selected = smartDeleteLocalFiles,
                                onClick = { onSetSmartDeleteLocalFiles(true) },
                            )
                            FilterChipPill(
                                label = "Playlists only",
                                selected = !smartDeleteLocalFiles,
                                onClick = { onSetSmartDeleteLocalFiles(false) },
                            )
                        }
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "${smartGroups.size} song group(s) · Tap KEEP / DEL on each video to choose (playlists, favorites & plays migrate to kept copy)",
                            color = p.tx2,
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Spacer(Modifier.height(8.dp))
                        LazyColumn(
                            modifier = Modifier
                                .fillMaxWidth()
                                .weight(1f, fill = false)
                                .heightIn(max = 360.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            itemsIndexed(smartGroups) { gi, g ->
                                val shape = RoundedCornerShape(12.dp)
                                val badgeCol = when (g.matchKind) {
                                    SmartMatchKind.SAME_VIDEO -> p.good
                                    SmartMatchKind.HYBRID -> p.accent2
                                    SmartMatchKind.AUDIO -> p.warn
                                    SmartMatchKind.METADATA -> p.accent
                                }
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(shape)
                                        .background(p.bg2.copy(alpha = 0.72f))
                                        .border(1.dp, p.border, shape)
                                        .padding(10.dp),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            "Song #${gi + 1} · ${g.matchKind.label} ${g.confidence}%",
                                            color = badgeCol,
                                            style = MaterialTheme.typography.labelMedium,
                                            modifier = Modifier.weight(1f),
                                        )
                                        val allKept = g.items.all { !it.remove }
                                        TextButton(onClick = { onToggleSmartKeepAll(gi) }) {
                                            Text(if (allKept) "Reset" else "Keep all", color = p.tx2, fontSize = 11.5.sp)
                                        }
                                    }
                                    Text(g.reason, color = p.tx3, style = MaterialTheme.typography.labelSmall)
                                    Spacer(Modifier.height(6.dp))
                                    g.items.forEachIndexed { ii, it ->
                                        val col = if (it.remove) p.bad else p.good
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .clickable { onToggleSmartItem(gi, ii) }
                                                .padding(vertical = 4.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Box(
                                                modifier = Modifier
                                                    .clip(RoundedCornerShape(6.dp))
                                                    .background(col.copy(alpha = 0.18f))
                                                    .border(1.dp, col.copy(alpha = 0.55f), RoundedCornerShape(6.dp))
                                                    .padding(horizontal = 7.dp, vertical = 3.dp),
                                            ) {
                                                Text(
                                                    if (it.remove) "DEL" else "KEEP",
                                                    color = col,
                                                    fontFamily = JetBrainsMonoFamily,
                                                    fontSize = 10.sp,
                                                    fontWeight = FontWeight.Bold,
                                                )
                                            }
                                            IconButton(
                                                onClick = { onPreviewTrack(it.path) },
                                                modifier = Modifier.size(30.dp),
                                            ) {
                                                Icon(Icons.Rounded.PlayArrow, contentDescription = "Preview", tint = p.tx1, modifier = Modifier.size(18.dp))
                                            }
                                            Column(modifier = Modifier.weight(1f)) {
                                                Text(
                                                    it.title,
                                                    color = if (it.remove) p.tx2 else p.tx1,
                                                    style = MaterialTheme.typography.bodySmall,
                                                    fontWeight = FontWeight.SemiBold,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                                val src = if (it.isOnline) {
                                                    "YouTube · ${it.ytId ?: "online"}"
                                                } else {
                                                    "Local .${it.ext} · ${formatBytes(it.fileBytes)}"
                                                }
                                                val pls = if (it.playlists.isNotEmpty()) " · in: ${it.playlists.joinToString(", ")}" else ""
                                                Text(
                                                    "${it.artist} · ${formatDuration(it.durationSecs)} · $src$pls",
                                                    color = p.tx3,
                                                    fontSize = 10.5.sp,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        ActionPill(
                            label = if (selectedCount > 0) "Remove Selected ($selectedCount)" else "Nothing Selected",
                            icon = Icons.Rounded.DeleteOutline,
                            primary = selectedCount > 0,
                            modifier = Modifier.fillMaxWidth(),
                            onClick = { if (selectedCount > 0) onApplySmartCleanup() },
                        )
                    }
                }
            }
            Spacer(Modifier.height(22.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun SpeedAndSleepSheet(
    currentSpeed: Float,
    currentSleep: SleepTimerMode,
    sleepRemainingMs: Long,
    onSetSpeed: (Float) -> Unit,
    onSetSleep: (SleepTimerMode) -> Unit,
    onDismiss: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val speeds = listOf(0.75f, 0.9f, 1.0f, 1.15f, 1.25f, 1.5f, 1.75f, 2.0f)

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
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Speed, contentDescription = null, tint = p.accent2, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text("Playback Speed", style = MaterialTheme.typography.titleMedium, color = p.tx1)
            }
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (spd in speeds) {
                    val label = if (spd == 1.0f) "1.0×" else "${spd}×"
                    FilterChipPill(
                        label = label,
                        selected = kotlin.math.abs(currentSpeed - spd) < 0.02f,
                        onClick = { onSetSpeed(spd) },
                    )
                }
            }

            Spacer(Modifier.height(16.dp))
            HorizontalDivider(color = p.border)
            Spacer(Modifier.height(14.dp))

            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.Bedtime, contentDescription = null, tint = p.accent2, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(
                    if (sleepRemainingMs > 0L) "Sleep Timer (${formatDuration(sleepRemainingMs / 1000L)} left)"
                    else "Sleep Timer",
                    style = MaterialTheme.typography.titleMedium,
                    color = p.tx1,
                )
            }
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (mode in SleepTimerMode.entries) {
                    FilterChipPill(
                        label = mode.label,
                        selected = currentSleep == mode,
                        onClick = { onSetSleep(mode) },
                    )
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Composable
private fun ModalToggleRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    enabled: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val p = LocalMusicPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(title, color = p.tx1, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold))
            Text(subtitle, color = p.tx2, style = MaterialTheme.typography.bodySmall)
        }
        Spacer(Modifier.width(8.dp))
        Switch(
            checked = checked,
            enabled = enabled,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color(0xFF0A0B0F),
                checkedTrackColor = p.accent2,
            ),
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MergePlaylistsSheet(
    playlists: List<Playlist>,
    onDismiss: () -> Unit,
    onCreateMerged: (name: String, selectedIds: Set<String>, smartDedup: Boolean, autoRemoveSourceDups: Boolean) -> Unit,
) {
    val p = LocalMusicPalette.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var name by remember { mutableStateOf("All Playlists Mix") }
    var selectedIds by remember(playlists) { mutableStateOf(playlists.map { it.id }.toSet()) }
    var smartDedup by remember { mutableStateOf(true) }
    var autoRemoveSourceDups by remember { mutableStateOf(false) }

    val selectedTracks = playlists.filter { it.id in selectedIds }.sumOf { it.paths.size }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = p.bg1,
        contentColor = p.tx1,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Text("Combine Playlists", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Spacer(Modifier.height(10.dp))
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("New playlist name") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            ModalToggleRow(
                title = "Advanced same-song detection",
                subtitle = "Skip duplicate versions of the same song (different videos/titles)",
                checked = smartDedup,
                enabled = true,
                onCheckedChange = { smartDedup = it },
            )
            ModalToggleRow(
                title = "Auto-remove duplicates from source playlists",
                subtitle = "Also remove detected duplicate entries from selected playlists",
                checked = autoRemoveSourceDups,
                enabled = smartDedup,
                onCheckedChange = { autoRemoveSourceDups = it },
            )
            Spacer(Modifier.height(6.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "Sources (${selectedIds.size}/${playlists.size} · $selectedTracks tracks)",
                    color = p.tx2,
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = { selectedIds = playlists.map { it.id }.toSet() }) {
                    Text("All", color = p.accent2)
                }
                TextButton(onClick = { selectedIds = emptySet() }) {
                    Text("None", color = p.tx2)
                }
            }
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .heightIn(max = 260.dp),
            ) {
                items(playlists, key = { it.id }) { pl ->
                    val checked = pl.id in selectedIds
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                selectedIds = if (checked) selectedIds - pl.id else selectedIds + pl.id
                            }
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = checked,
                            onCheckedChange = { isChecked ->
                                selectedIds = if (isChecked) selectedIds + pl.id else selectedIds - pl.id
                            },
                        )
                        Text(
                            pl.name,
                            color = p.tx1,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                        Text("${pl.paths.size} tracks", color = p.tx3, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
            ActionPill(
                label = "Create Merged Playlist",
                icon = Icons.Rounded.CheckCircle,
                primary = name.trim().isNotEmpty() && selectedIds.isNotEmpty(),
                modifier = Modifier.fillMaxWidth(),
                onClick = {
                    if (name.trim().isNotEmpty() && selectedIds.isNotEmpty()) {
                        onCreateMerged(name, selectedIds, smartDedup, autoRemoveSourceDups)
                    }
                },
            )
            Spacer(Modifier.height(14.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlaylistDupPromptSheet(
    prompt: PlaylistDupPromptState,
    onSkip: () -> Unit,
    onAddAnyway: () -> Unit,
    onDeleteDuplicate: () -> Unit,
) {
    val p = LocalMusicPalette.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onSkip,
        sheetState = sheetState,
        containerColor = p.bg1,
        contentColor = p.tx1,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            Text("Duplicate song in \"${prompt.playlistName}\"", style = MaterialTheme.typography.headlineSmall, color = p.tx1)
            Spacer(Modifier.height(6.dp))
            Text(
                "${prompt.matchKind.label} · ${prompt.confidence}% — ${prompt.reason}",
                color = p.warn,
                style = MaterialTheme.typography.bodySmall,
            )
            Spacer(Modifier.height(10.dp))
            val shape = RoundedCornerShape(12.dp)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(p.bg2.copy(alpha = 0.72f))
                    .border(1.dp, p.border, shape)
                    .padding(12.dp),
            ) {
                Text("Already in playlist", color = p.good, style = MaterialTheme.typography.labelMedium)
                Text("${prompt.existingTitle} — ${prompt.existingArtist}", color = p.tx1, style = MaterialTheme.typography.bodyMedium)
                Spacer(Modifier.height(8.dp))
                Text("Track you are adding", color = p.warn, style = MaterialTheme.typography.labelMedium)
                Text("${prompt.candidateTrack.displayTitle} — ${prompt.candidateTrack.displayArtist}", color = p.tx1, style = MaterialTheme.typography.bodyMedium)
            }
            Spacer(Modifier.height(14.dp))
            ActionPill(
                label = "Skip (keep existing)",
                icon = Icons.Rounded.CheckCircle,
                primary = true,
                modifier = Modifier.fillMaxWidth(),
                onClick = onSkip,
            )
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ActionPill(
                    label = if (!prompt.candidateTrack.isOnline) "Delete duplicate" else "Remove duplicate",
                    icon = Icons.Rounded.DeleteOutline,
                    primary = false,
                    modifier = Modifier.weight(1f),
                    onClick = onDeleteDuplicate,
                )
                ActionPill(
                    label = "Add anyway",
                    icon = Icons.Rounded.Add,
                    primary = false,
                    modifier = Modifier.weight(1f),
                    onClick = onAddAnyway,
                )
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}
