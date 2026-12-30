package com.oniolivvs.musicplayer.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.CleaningServices
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.FileUpload
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material.icons.rounded.Save
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.BuildConfig
import com.oniolivvs.musicplayer.model.SleepTimerMode
import com.oniolivvs.musicplayer.model.StatLeaderboardRow
import com.oniolivvs.musicplayer.model.formatBytes
import com.oniolivvs.musicplayer.model.formatTotalMinutes
import com.oniolivvs.musicplayer.player.PlayerUiState
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.TrackArtwork
import com.oniolivvs.musicplayer.ui.theme.AccentPresets
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette
import com.oniolivvs.musicplayer.ui.theme.ThemePresets
import kotlin.math.roundToInt

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StatsSettingsScreen(
    ui: MainUiState,
    player: PlayerUiState,
    onPlayTrackPath: (String) -> Unit,
    onFilterArtist: (String) -> Unit,
    onOpenPlaylist: (String) -> Unit,
    onResetStats: () -> Unit,
    onSetTheme: (String) -> Unit,
    onSetAccent: (String) -> Unit,
    onSetFontFamily: (String) -> Unit,
    onSetArtworkTheme: (Boolean) -> Unit,
    onPickWallpaper: () -> Unit,
    onClearWallpaper: () -> Unit,
    onSetBgBlur: (Int) -> Unit,
    onSetBgDim: (Int) -> Unit,
    onSetCompactRows: (Boolean) -> Unit,
    onSetRecoEnabled: (Boolean) -> Unit,
    onSetNormalize: (Boolean) -> Unit,
    onSetResumePlayback: (Boolean) -> Unit,
    onSetContinueWithLibrary: (Boolean) -> Unit,
    onSetShuffleDefault: (Boolean) -> Unit,
    onSetRepeatDefault: (String) -> Unit,
    onSetPlaybackSpeed: (Float) -> Unit,
    onSetSleepTimer: (SleepTimerMode) -> Unit,
    onSetAutoLyrics: (Boolean) -> Unit,
    onSetLyricsSaveLocal: (Boolean) -> Unit,
    onSetLyricsLrclib: (Boolean) -> Unit,
    onSetLyricsYoutubeCaptions: (Boolean) -> Unit,
    onSetLyricsLanguage: (String) -> Unit,
    onSetDownloadQuality: (String) -> Unit,
    onSetAutoSaveImports: (Boolean) -> Unit,
    onSetAutoFollowImports: (Boolean) -> Unit,
    onSetAutoDownloadFollows: (Boolean) -> Unit,
    onOpenImport: () -> Unit,
    onCheckFollowedNow: () -> Unit,
    onSaveSpotifyCreds: (String, String) -> Unit,
    onClearSpotifyCreds: () -> Unit,
    onRescanLocal: () -> Unit,
    onScanDuplicates: () -> Unit,
    onScanSmartDuplicates: () -> Unit,
    onSetPlaylistDedupOnAdd: (Boolean) -> Unit = {},
    onCleanPartials: () -> Unit,
    onSetShowBlocked: (Boolean) -> Unit,
    onUnblockTrack: (String) -> Unit,
    onExportBackup: () -> Unit,
    onImportBackup: () -> Unit,
    onCreateSnapshot: () -> Unit,
    onRestoreSnapshot: (String) -> Unit,
    onSaveGithubToken: (String) -> Unit,
    onClearGithubToken: () -> Unit,
    onSetSyncAuto: (Boolean) -> Unit,
    onSetGdriveEnabled: (Boolean) -> Unit,
    onSetGdriveClientId: (String) -> Unit,
    onSetGdriveFolderName: (String) -> Unit,
    onSaveGdriveSecret: (String) -> Unit,
    onClearGdriveSecret: () -> Unit,
    onConnectGdrive: () -> Unit,
    onCancelGdriveAuth: () -> Unit,
    onDisconnectGdrive: () -> Unit,
    onSyncNow: () -> Unit,
    onCheckUpdate: () -> Unit,
    onOpenUrl: (String) -> Unit,
) {
    val p = LocalMusicPalette.current
    var section by remember { mutableIntStateOf(0) } // 0 = Stats, 1 = Settings
    var settingsTab by remember { mutableIntStateOf(0) } // 0..4
    var chartByTime by remember { mutableStateOf(false) }
    var showLeastPlayed by remember { mutableStateOf(false) }
    var confirmResetStats by remember { mutableStateOf(false) }

    var tokenInput by remember { mutableStateOf("") }
    var spIdInput by remember { mutableStateOf("") }
    var spSecretInput by remember { mutableStateOf("") }
    var gdClientIdInput by remember(ui.settings.syncGdriveClientId) { mutableStateOf(ui.settings.syncGdriveClientId) }
    var gdFolderInput by remember(ui.settings.syncGdriveFolderName) { mutableStateOf(ui.settings.syncGdriveFolderName) }
    var gdSecretInput by remember { mutableStateOf("") }
    var showGdSetup by remember {
        mutableStateOf(com.oniolivvs.musicplayer.data.GoogleDriveSyncClient.effectiveClientId(ui.settings.syncGdriveClientId).isEmpty())
    }

    val stats = remember(ui.plays, ui.dailyStats, ui.history, ui.playlists, ui.favorites, ui.localTracks, ui.onlineTracks) {
        ui.computeStatsSummary()
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 12.dp, bottom = 148.dp, start = 16.dp, end = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Column {
                Text("Stats & Settings", style = MaterialTheme.typography.headlineLarge, color = p.tx1)
                Spacer(Modifier.height(10.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChipPill(
                        label = "Listening Stats",
                        selected = section == 0,
                        leadingIcon = Icons.Rounded.BarChart,
                        onClick = { section = 0 },
                    )
                    FilterChipPill(
                        label = "Settings & Sync",
                        selected = section == 1,
                        leadingIcon = Icons.Rounded.Settings,
                        onClick = { section = 1 },
                    )
                }
            }
        }

        if (section == 0) {
            // ── 1. Four KPI Cards (2x2 grid matching Windows views/stats.rs) ──
            item {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        StatKpiCard(
                            label = "Listening Time",
                            value = formatTotalMinutes(stats.totalSecs),
                            sub = if (stats.activeDaysCount > 0) "%.0f min/day · %dd".format(stats.avgMinsPerActiveDay, stats.activeDaysCount) else "Start playing",
                            modifier = Modifier.weight(1f),
                        )
                        StatKpiCard(
                            label = "Total Plays",
                            value = "${stats.totalPlays}",
                            sub = if (stats.playsLast7d > 0) "${stats.playsLast7d} last 7d · %.1fm avg".format(stats.avgMinsPerPlay) else "No recent plays",
                            modifier = Modifier.weight(1f),
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        StatKpiCard(
                            label = "Tracks Discovered",
                            value = "${stats.distinctTracks}",
                            sub = "${stats.distinctArtists} artists · ${stats.favoritesCount} favs",
                            modifier = Modifier.weight(1f),
                        )
                        StatKpiCard(
                            label = "Library Coverage",
                            value = "${stats.coveragePct}%",
                            sub = "${stats.playedInLibraryCount}/${stats.libraryCount} tracks",
                            progress = stats.coveragePct / 100f,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }

            // ── 2. Dual Spotlights (#1 Top Track + #1 Top Artist) ──
            if (stats.topTrack != null || stats.topArtist != null) {
                item {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        stats.topTrack?.let { fav ->
                            val shape = RoundedCornerShape(16.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(p.accent.copy(alpha = 0.14f))
                                    .border(1.dp, p.accent2.copy(alpha = 0.45f), shape)
                                    .clickable { onPlayTrackPath(fav.key) }
                                    .padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                TrackArtwork(artworkUri = fav.artworkUri, size = 56.dp, cornerRadius = 10.dp)
                                Spacer(Modifier.width(12.dp))
                                Column(modifier = Modifier.weight(1f)) {
                                    Text("TOP TRACK · #1", color = p.accent2, style = MaterialTheme.typography.labelSmall)
                                    Text(fav.label, color = p.tx1, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text("${fav.sub} · ${fav.plays}× · ${formatTotalMinutes(fav.secs)}", color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                            }
                        }
                        stats.topArtist?.let { art ->
                            val shape = RoundedCornerShape(16.dp)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(p.bg1.copy(alpha = 0.88f))
                                    .border(1.dp, p.borderStrong, shape)
                                    .clickable { onFilterArtist(art.name) }
                                    .padding(14.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text("TOP ARTIST · ${art.sharePct}% OF PLAYS", color = p.accent2, style = MaterialTheme.typography.labelSmall)
                                    Text(art.name, color = p.tx1, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text("${art.plays} plays · ${formatTotalMinutes(art.secs)} · ${art.distinctTracks} tracks", color = p.tx2, style = MaterialTheme.typography.bodySmall)
                                }
                            }
                        }
                    }
                }
            }

            // ── 3. 14-Day Activity Chart + Streak + Peak Day ──
            item {
                val maxVal = stats.trend14d.maxOfOrNull {
                    if (chartByTime) it.second.secs else it.second.plays.toDouble()
                }?.coerceAtLeast(1.0) ?: 1.0

                GlassCard(title = "14-Day Listening Trend") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            FilterChipPill(label = "Plays", selected = !chartByTime, onClick = { chartByTime = false })
                            FilterChipPill(label = "Minutes", selected = chartByTime, onClick = { chartByTime = true })
                        }
                        Text(
                            buildString {
                                if (stats.currentStreakDays > 0) append("${stats.currentStreakDays}d streak")
                                if (stats.peakDayPlays > 0) {
                                    if (isNotEmpty()) append(" · ")
                                    append("Peak ${stats.peakDayLabel} (${stats.peakDayPlays}×)")
                                }
                            }.ifBlank { "No activity yet" },
                            color = p.tx2,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(92.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.Bottom,
                    ) {
                        stats.trend14d.forEach { (day, ds) ->
                            val raw = if (chartByTime) ds.secs else ds.plays.toDouble()
                            val frac = (raw / maxVal).toFloat().coerceIn(0f, 1f)
                            Column(
                                modifier = Modifier.weight(1f),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.Bottom,
                            ) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height((frac * 64f).dp.coerceAtLeast(3.dp))
                                        .clip(RoundedCornerShape(topStart = 4.dp, topEnd = 4.dp))
                                        .background(if (raw > 0.0) p.accent2 else p.bg3),
                                )
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    day.takeLast(2),
                                    color = p.tx3,
                                    fontFamily = JetBrainsMonoFamily,
                                    fontSize = 9.sp,
                                )
                            }
                        }
                    }
                }
            }

            // ── 4. Time-of-Day Listening Rhythm ──
            if (stats.dayParts.total > 0) {
                item {
                    val dp = stats.dayParts
                    val maxP = maxOf(dp.morning, dp.afternoon, dp.evening, dp.night, 1)
                    GlassCard(title = "Time-of-Day Rhythm") {
                        val buckets = listOf(
                            "Morning (6–12h)" to dp.morning,
                            "Afternoon (12–18h)" to dp.afternoon,
                            "Evening (18–24h)" to dp.evening,
                            "Night (0–6h)" to dp.night,
                        )
                        buckets.forEach { (lbl, cnt) ->
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(lbl, color = p.tx2, style = MaterialTheme.typography.bodySmall, modifier = Modifier.width(126.dp))
                                LinearProgressIndicator(
                                    progress = { (cnt.toFloat() / maxP.toFloat()).coerceIn(0f, 1f) },
                                    modifier = Modifier.weight(1f).height(6.dp).clip(RoundedCornerShape(99.dp)),
                                    color = p.accent2,
                                    trackColor = p.bg3,
                                )
                                Spacer(Modifier.width(8.dp))
                                Text("$cnt", color = p.tx1, fontFamily = JetBrainsMonoFamily, fontSize = 11.5.sp)
                            }
                        }
                    }
                }
            }

            // ── 5. Leaderboards: Top Tracks, Top Artists, Top Playlists, Top Albums ──
            if (stats.topTracks.isNotEmpty()) {
                item {
                    LeaderboardCard(
                        title = "Most Played Tracks",
                        rows = stats.topTracks,
                        showArt = true,
                        onRowClick = { onPlayTrackPath(it.key) },
                    )
                }
            }
            if (stats.topArtists.isNotEmpty()) {
                item {
                    LeaderboardCard(
                        title = "Top Artists",
                        rows = stats.topArtists,
                        showArt = false,
                        onRowClick = { onFilterArtist(it.key) },
                    )
                }
            }
            if (stats.topPlaylists.isNotEmpty()) {
                item {
                    LeaderboardCard(
                        title = "Top Playlists",
                        rows = stats.topPlaylists,
                        showArt = false,
                        onRowClick = { onOpenPlaylist(it.key) },
                    )
                }
            }
            if (stats.topAlbums.isNotEmpty()) {
                item {
                    LeaderboardCard(
                        title = "Top Albums",
                        rows = stats.topAlbums,
                        showArt = false,
                        onRowClick = { onFilterArtist(it.key) },
                    )
                }
            }
            if (stats.leastTracks.isNotEmpty()) {
                item {
                    GlassCard(title = "Least Played & Maintenance") {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilterChipPill(
                                label = if (showLeastPlayed) "Hide Least Played" else "Show Least Played (${stats.leastTracks.size})",
                                selected = showLeastPlayed,
                                onClick = { showLeastPlayed = !showLeastPlayed },
                            )
                            FilterChipPill(
                                label = "Reset Stats",
                                selected = false,
                                leadingIcon = Icons.Rounded.DeleteOutline,
                                onClick = { confirmResetStats = true },
                            )
                        }
                        if (showLeastPlayed) {
                            Spacer(Modifier.height(10.dp))
                            stats.leastTracks.forEachIndexed { i, row ->
                                LeaderboardRowView(index = i, row = row, showArt = true, onClick = { onPlayTrackPath(row.key) })
                            }
                        }
                    }
                }
            }
        } else {
            // ── SETTINGS SUB-TABS (matching Windows Settings categories) ──
            item {
                val tabs = listOf("Appearance", "Playback", "Import & APIs", "Backup & Disk", "Sync & Updates")
                LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(tabs.indices.toList()) { idx ->
                        FilterChipPill(
                            label = tabs[idx],
                            selected = settingsTab == idx,
                            onClick = { settingsTab = idx },
                        )
                    }
                }
            }

            when (settingsTab) {
                0 -> {
                    // ── APPEARANCE ──
                    item {
                        GlassCard(title = "Theme, Accent & Typography") {
                            Text("Base Theme", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                ThemePresets.forEach { (key, label) ->
                                    FilterChipPill(
                                        label = label,
                                        selected = ui.settings.theme == key,
                                        onClick = { onSetTheme(key) },
                                    )
                                }
                            }
                            Spacer(Modifier.height(12.dp))
                            Text("Accent Color", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(8.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                AccentPresets.forEach { (key, colors) ->
                                    val selected = ui.settings.accent == key
                                    Box(
                                        modifier = Modifier
                                            .size(30.dp)
                                            .clip(CircleShape)
                                            .background(colors.first)
                                            .border(
                                                width = if (selected) 2.5.dp else 1.dp,
                                                color = if (selected) Color.White else p.border,
                                                shape = CircleShape,
                                            )
                                            .clickable { onSetAccent(key) },
                                    )
                                }
                            }
                            Spacer(Modifier.height(12.dp))
                            Text("Font Family", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                FilterChipPill("Plus Jakarta Sans", ui.settings.fontFamily == "jakarta") { onSetFontFamily("jakarta") }
                                FilterChipPill("System Default", ui.settings.fontFamily == "system") { onSetFontFamily("system") }
                            }
                        }
                    }
                    item {
                        GlassCard(title = "Dynamic Artwork, Wallpaper & Layout") {
                            SettingToggle(
                                title = "Dynamic Artwork Theme",
                                subtitle = "Derives glass tint & WCAG accents from Now Playing cover art",
                                checked = ui.settings.artworkTheme,
                                onCheckedChange = onSetArtworkTheme,
                            )
                            Spacer(Modifier.height(6.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                ActionPill(
                                    label = "Custom Wallpaper",
                                    icon = Icons.Rounded.Image,
                                    primary = false,
                                    modifier = Modifier.weight(1f),
                                    onClick = onPickWallpaper,
                                )
                                if (ui.settings.bgImage.isNotBlank()) {
                                    ActionPill(
                                        label = "Clear",
                                        icon = Icons.Rounded.Close,
                                        primary = false,
                                        onClick = onClearWallpaper,
                                    )
                                }
                            }
                            Spacer(Modifier.height(10.dp))
                            Text("Backdrop Blur: ${ui.settings.bgBlur}", color = p.tx2, style = MaterialTheme.typography.bodySmall)
                            Slider(
                                value = ui.settings.bgBlur.toFloat(),
                                onValueChange = { onSetBgBlur(it.roundToInt()) },
                                valueRange = 0f..40f,
                                colors = SliderDefaults.colors(thumbColor = p.tx1, activeTrackColor = p.accent2),
                            )
                            Text("Backdrop Dim: ${ui.settings.bgDim}%", color = p.tx2, style = MaterialTheme.typography.bodySmall)
                            Slider(
                                value = ui.settings.bgDim.toFloat(),
                                onValueChange = { onSetBgDim(it.roundToInt()) },
                                valueRange = 0f..90f,
                                colors = SliderDefaults.colors(thumbColor = p.tx1, activeTrackColor = p.accent2),
                            )
                            SettingToggle(
                                title = "Compact Track Rows",
                                subtitle = "Fit more tracks on screen",
                                checked = ui.settings.compactRows,
                                onCheckedChange = onSetCompactRows,
                            )
                            SettingToggle(
                                title = "Show Quick Picks Rail",
                                subtitle = "Display favorites & recent picks at top of Library",
                                checked = ui.settings.recoEnabled,
                                onCheckedChange = onSetRecoEnabled,
                            )
                        }
                    }
                }

                1 -> {
                    // ── PLAYBACK & LYRICS ──
                    item {
                        GlassCard(title = "Audio & Playback") {
                            SettingToggle(
                                title = "Audio Normalization",
                                subtitle = "Gentle loudness leveling via Android LoudnessEnhancer",
                                checked = ui.settings.normalizeDefault,
                                onCheckedChange = onSetNormalize,
                            )
                            SettingToggle(
                                title = "Resume Playback on Launch",
                                subtitle = "Restore your previous queue and track position",
                                checked = ui.settings.resumePlayback,
                                onCheckedChange = onSetResumePlayback,
                            )
                            SettingToggle(
                                title = "Continue with Library",
                                subtitle = "Queue surrounding library tracks when tapping a song",
                                checked = ui.settings.continueWithLibrary,
                                onCheckedChange = onSetContinueWithLibrary,
                            )
                            SettingToggle(
                                title = "Shuffle by Default",
                                subtitle = "Enable shuffle automatically on startup",
                                checked = ui.settings.shuffleDefault,
                                onCheckedChange = onSetShuffleDefault,
                            )
                            Spacer(Modifier.height(8.dp))
                            Text("Default Repeat Mode", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                listOf("off" to "Off", "all" to "Repeat All", "one" to "Repeat One").forEach { (k, lbl) ->
                                    FilterChipPill(lbl, ui.settings.repeatDefault == k) { onSetRepeatDefault(k) }
                                }
                            }
                            Spacer(Modifier.height(10.dp))
                            Text("Playback Speed (${player.playbackSpeed}×)", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                listOf(0.75f, 1.0f, 1.25f, 1.5f, 2.0f).forEach { spd ->
                                    FilterChipPill("${spd}×", kotlin.math.abs(player.playbackSpeed - spd) < 0.02f) {
                                        onSetPlaybackSpeed(spd)
                                    }
                                }
                            }
                            Spacer(Modifier.height(10.dp))
                            Text("Sleep Timer", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                SleepTimerMode.entries.forEach { mode ->
                                    FilterChipPill(mode.label, player.sleepTimer == mode) { onSetSleepTimer(mode) }
                                }
                            }
                        }
                    }
                    item {
                        GlassCard(title = "Synced Lyrics & Captions") {
                            SettingToggle(
                                title = "Auto-load Synced Lyrics",
                                subtitle = "Fetch synchronized lyrics automatically when tracks start",
                                checked = ui.settings.autoLyrics,
                                onCheckedChange = onSetAutoLyrics,
                            )
                            SettingToggle(
                                title = "LRCLIB Lyrics Provider",
                                subtitle = "Query LRCLIB exact + search for synced LRC lyrics",
                                checked = ui.settings.lyricsLrclib,
                                onCheckedChange = onSetLyricsLrclib,
                            )
                            SettingToggle(
                                title = "YouTube Timed Captions Fallback",
                                subtitle = "Use YouTube subtitles when LRCLIB has no match",
                                checked = ui.settings.lyricsYoutubeCaptions,
                                onCheckedChange = onSetLyricsYoutubeCaptions,
                            )
                            SettingToggle(
                                title = "Cache .lrc Locally",
                                subtitle = "Save fetched lyrics on-device for instant offline viewing",
                                checked = ui.settings.lyricsSaveLocal,
                                onCheckedChange = onSetLyricsSaveLocal,
                            )
                            Spacer(Modifier.height(8.dp))
                            Text("Preferred Caption Language", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                listOf("auto" to "Auto", "en" to "EN", "ja" to "JA", "fr" to "FR", "ko" to "KO", "es" to "ES").forEach { (code, lbl) ->
                                    FilterChipPill(lbl, ui.settings.lyricsLanguage == code) { onSetLyricsLanguage(code) }
                                }
                            }
                        }
                    }
                }

                2 -> {
                    // ── IMPORT & APIs (YouTube + Spotify) ──
                    item {
                        GlassCard(title = "Universal Importer (Spotify & YouTube)") {
                            Text(
                                "Import public Spotify playlists/albums/tracks, YouTube videos/playlists/Shorts/Music, or plain-text track lists.",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Spacer(Modifier.height(10.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                ActionPill(
                                    label = "Open Importer",
                                    icon = Icons.Rounded.FileUpload,
                                    primary = true,
                                    modifier = Modifier.weight(1f),
                                    onClick = onOpenImport,
                                )
                                ActionPill(
                                    label = if (ui.followChecking) "Checking…" else "Sync Follows (${ui.follows.size})",
                                    icon = Icons.Rounded.Sync,
                                    primary = false,
                                    onClick = onCheckFollowedNow,
                                )
                            }
                            Spacer(Modifier.height(10.dp))
                            Text("Offline Download Quality", color = p.tx2, style = MaterialTheme.typography.labelMedium)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                listOf("best", "320", "256", "192", "128").forEach { q ->
                                    FilterChipPill(if (q == "best") "Best" else "${q}k", ui.settings.downloadQuality == q) {
                                        onSetDownloadQuality(q)
                                    }
                                }
                            }
                            Spacer(Modifier.height(8.dp))
                            SettingToggle("Auto-save Imports Offline", "Download imported tracks as .m4a automatically", ui.settings.autoSaveImports, onSetAutoSaveImports)
                            SettingToggle("Auto-follow YouTube Playlists", "Track imported YouTube playlists for future songs", ui.settings.autoFollowImports, onSetAutoFollowImports)
                            SettingToggle("Auto-download Followed Updates", "Download newly discovered tracks in followed lists", ui.settings.autoDownloadFollows, onSetAutoDownloadFollows)
                        }
                    }
                    item {
                        GlassCard(title = "Optional Spotify API Credentials") {
                            Text(
                                "Public Spotify playlists already work keyless via embed token. Add optional Client ID/Secret (encrypted in Android Keystore) for higher rate limits.",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Spacer(Modifier.height(10.dp))
                            if (!ui.hasSpotifyCreds) {
                                OutlinedTextField(
                                    value = spIdInput,
                                    onValueChange = { spIdInput = it },
                                    singleLine = true,
                                    label = { Text("Spotify Client ID") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(8.dp))
                                OutlinedTextField(
                                    value = spSecretInput,
                                    onValueChange = { spSecretInput = it },
                                    singleLine = true,
                                    visualTransformation = PasswordVisualTransformation(),
                                    label = { Text("Spotify Client Secret") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(8.dp))
                                ActionPill(
                                    label = "Save Encrypted Credentials",
                                    icon = Icons.Rounded.Key,
                                    primary = true,
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = {
                                        if (spIdInput.isNotBlank() && spSecretInput.isNotBlank()) {
                                            onSaveSpotifyCreds(spIdInput.trim(), spSecretInput.trim())
                                            spIdInput = ""
                                            spSecretInput = ""
                                        }
                                    },
                                )
                            } else {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text("Spotify API credentials stored securely", color = p.good, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                                    ActionPill(label = "Clear", icon = Icons.Rounded.DeleteOutline, primary = false, onClick = onClearSpotifyCreds)
                                }
                            }
                        }
                    }
                }

                3 -> {
                    // ── BACKUP & DISK (1:1 with Windows Backup v2 & Disk tabs) ──
                    item {
                        GlassCard(title = "Portable Backup v2 (PC ↔ Android)") {
                            Text(
                                "Exports/imports playlists, favorites, follows, stats, history, online metadata & portable settings (secrets omitted). 100% compatible with Music Player Windows.",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Spacer(Modifier.height(10.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                ActionPill(
                                    label = "Export JSON",
                                    icon = Icons.Rounded.FileDownload,
                                    primary = true,
                                    modifier = Modifier.weight(1f),
                                    onClick = onExportBackup,
                                )
                                ActionPill(
                                    label = "Import JSON",
                                    icon = Icons.Rounded.FileUpload,
                                    primary = false,
                                    modifier = Modifier.weight(1f),
                                    onClick = onImportBackup,
                                )
                            }
                            Spacer(Modifier.height(12.dp))
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text("Quick Local Snapshots (keeps 5)", color = p.tx2, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                                ActionPill(label = "Snapshot", icon = Icons.Rounded.Save, primary = false, onClick = onCreateSnapshot)
                            }
                            if (ui.localSnapshots.isEmpty()) {
                                Spacer(Modifier.height(6.dp))
                                Text("No local snapshots yet.", color = p.tx3, style = MaterialTheme.typography.bodySmall)
                            } else {
                                Spacer(Modifier.height(6.dp))
                                ui.localSnapshots.forEach { snap ->
                                    Row(
                                        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(snap.name, color = p.tx1, fontFamily = JetBrainsMonoFamily, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                            Text(formatBytes(snap.bytes), color = p.tx3, style = MaterialTheme.typography.bodySmall)
                                        }
                                        ActionPill(label = "Restore", icon = Icons.Rounded.Restore, primary = false, onClick = { onRestoreSnapshot(snap.path) })
                                    }
                                }
                            }
                        }
                    }
                    item {
                        GlassCard(title = "Storage, Duplicates & Blocked Tracks") {
                            Text(
                                "Offline downloads: ${ui.downloadsCount} file(s) · ${formatBytes(ui.downloadsBytes)}",
                                color = p.tx1,
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            val storeBytes = ui.storeHealth.sumOf { it.bytes }
                            val bakCount = ui.storeHealth.count { it.hasBackup }
                            Text(
                                "Store integrity: ${ui.storeHealth.size} files (${formatBytes(storeBytes)}) · $bakCount .bak mirrors",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Spacer(Modifier.height(10.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                ActionPill(
                                    label = "Exact Duplicates",
                                    icon = Icons.Rounded.CleaningServices,
                                    primary = false,
                                    modifier = Modifier.weight(1f),
                                    onClick = onScanDuplicates,
                                )
                                ActionPill(
                                    label = "Clean .part",
                                    icon = Icons.Rounded.DeleteOutline,
                                    primary = false,
                                    onClick = onCleanPartials,
                                )
                            }
                            Spacer(Modifier.height(8.dp))
                            SettingToggle(
                                title = "Check duplicates when adding to playlist",
                                subtitle = "Smart same-song check when adding a track — asks to skip or delete duplicates",
                                checked = ui.settings.playlistDedupOnAdd,
                                onCheckedChange = onSetPlaylistDedupOnAdd,
                            )
                            Spacer(Modifier.height(8.dp))
                            ActionPill(
                                label = "Advanced Anti-Duplicates (Same Song)",
                                icon = Icons.Rounded.AutoAwesome,
                                primary = true,
                                modifier = Modifier.fillMaxWidth(),
                                onClick = onScanSmartDuplicates,
                            )
                            Spacer(Modifier.height(8.dp))
                            ActionPill(
                                label = "Rescan Device Audio",
                                icon = Icons.Rounded.Refresh,
                                primary = false,
                                modifier = Modifier.fillMaxWidth(),
                                onClick = onRescanLocal,
                            )
                            Spacer(Modifier.height(8.dp))
                            SettingToggle(
                                title = "Show Blocked Tracks (${ui.blocked.size})",
                                subtitle = "Reveal hidden tracks inside Library",
                                checked = ui.settings.showBlocked,
                                onCheckedChange = onSetShowBlocked,
                            )
                            if (ui.blocked.isNotEmpty()) {
                                ui.blocked.take(6).forEach { bp ->
                                    val label = ui.trackIndex[com.oniolivvs.musicplayer.model.normKey(bp)]?.displayTitle ?: bp
                                    Row(
                                        modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(label, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                        TextButton(onClick = { onUnblockTrack(bp) }) {
                                            Text("Unblock", color = p.accent2, fontSize = 12.sp)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                4 -> {
                    // ── CLOUD SYNC & UPDATES ──
                    item {
                        val anyBackend = (ui.settings.syncGdriveEnabled && ui.gdriveConnected) ||
                            (ui.settings.syncGithubEnabled && ui.hasGithubToken)
                        GlassCard(title = "Cloud & Account Sync (PC ↔ Linux ↔ Android)") {
                            Text(
                                "Conflict-free merge of your full config (theme, accent, playback & lyrics prefs), playlists, saved YouTube tracks, favorites, follows & daily stats (`music-player-sync.json`).",
                                style = MaterialTheme.typography.bodySmall,
                                color = p.tx2,
                            )
                            Spacer(Modifier.height(8.dp))
                            SettingToggle(
                                title = "Auto-sync (startup & changes)",
                                subtitle = "Automatically merge & upload config, playlists, favorites & stats",
                                checked = ui.settings.syncAuto,
                                onCheckedChange = onSetSyncAuto,
                            )
                            Spacer(Modifier.height(8.dp))
                            ActionPill(
                                label = if (ui.syncing) "Syncing…" else "Sync Now (Merge All)",
                                icon = Icons.Rounded.CloudSync,
                                primary = anyBackend,
                                modifier = Modifier.fillMaxWidth(),
                                onClick = onSyncNow,
                            )
                            if (ui.syncing) {
                                Spacer(Modifier.height(8.dp))
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp, color = p.accent2)
                                    Spacer(Modifier.width(8.dp))
                                    Text(ui.syncStatus, color = p.tx2, style = MaterialTheme.typography.bodySmall)
                                }
                            } else if (ui.syncStatus.isNotBlank()) {
                                Spacer(Modifier.height(8.dp))
                                Text(ui.syncStatus, color = p.tx2, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                    item {
                        GlassCard(title = "Google Drive (Direct OAuth 2.0)") {
                            val gdStatus = when {
                                ui.gdriveWaiting -> "Waiting for browser authorization…"
                                ui.gdriveSessionExpired -> "Session expired — tap Reconnect"
                                ui.gdriveConnected -> "Connected: ${ui.gdriveEmail.ifBlank { "Google account ready" }}"
                                else -> "Not connected — minimal `drive.file` scope (MusicPlayer-Sync folder only)"
                            }
                            Text(
                                gdStatus,
                                style = MaterialTheme.typography.bodySmall,
                                color = when {
                                    ui.gdriveSessionExpired -> p.warn
                                    ui.gdriveConnected -> p.good
                                    else -> p.tx2
                                },
                            )
                            if (ui.gdriveConnected) {
                                Spacer(Modifier.height(6.dp))
                                SettingToggle(
                                    title = "Enable Google Drive sync",
                                    subtitle = "Folder: ${ui.settings.syncGdriveFolderName}",
                                    checked = ui.settings.syncGdriveEnabled,
                                    onCheckedChange = onSetGdriveEnabled,
                                )
                            }
                            if (!ui.gdriveError.isNullOrBlank()) {
                                Spacer(Modifier.height(6.dp))
                                Text(ui.gdriveError, color = p.bad, style = MaterialTheme.typography.bodySmall)
                            }
                            Spacer(Modifier.height(8.dp))
                            OutlinedTextField(
                                value = gdFolderInput,
                                onValueChange = {
                                    gdFolderInput = it
                                    onSetGdriveFolderName(it)
                                },
                                singleLine = true,
                                label = { Text("Google Drive folder name") },
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Spacer(Modifier.height(8.dp))
                            if (ui.gdriveWaiting) {
                                ActionPill(
                                    label = "Cancel Sign-In",
                                    icon = Icons.Rounded.DeleteOutline,
                                    primary = false,
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = onCancelGdriveAuth,
                                )
                            } else if (ui.gdriveConnected) {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    ActionPill(
                                        label = if (ui.gdriveSessionExpired) "Reconnect" else "Switch Account",
                                        icon = Icons.Rounded.Refresh,
                                        primary = ui.gdriveSessionExpired,
                                        modifier = Modifier.weight(1f),
                                        onClick = onConnectGdrive,
                                    )
                                    ActionPill(
                                        label = "Disconnect",
                                        icon = Icons.Rounded.DeleteOutline,
                                        primary = false,
                                        onClick = onDisconnectGdrive,
                                    )
                                }
                            } else {
                                ActionPill(
                                    label = "Connect Google Drive",
                                    icon = Icons.Rounded.CloudSync,
                                    primary = true,
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = onConnectGdrive,
                                )
                            }
                            Spacer(Modifier.height(6.dp))
                            TextButton(onClick = { showGdSetup = !showGdSetup }) {
                                Text(
                                    if (showGdSetup) "Hide OAuth Client ID & Secret" else "OAuth Client ID & Secret (setup)",
                                    color = p.accent2,
                                    fontSize = 12.sp,
                                )
                            }
                            if (showGdSetup) {
                                OutlinedTextField(
                                    value = gdClientIdInput,
                                    onValueChange = {
                                        gdClientIdInput = it
                                        onSetGdriveClientId(it)
                                    },
                                    singleLine = true,
                                    label = { Text("Google OAuth Client ID (Desktop)") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(6.dp))
                                OutlinedTextField(
                                    value = gdSecretInput,
                                    onValueChange = { gdSecretInput = it },
                                    singleLine = true,
                                    visualTransformation = PasswordVisualTransformation(),
                                    label = { Text(if (ui.gdriveHasSecret) "Replace Client Secret (saved)" else "Client Secret (optional)") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(6.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    ActionPill(
                                        label = "Save Secret",
                                        icon = Icons.Rounded.Key,
                                        primary = false,
                                        modifier = Modifier.weight(1f),
                                        onClick = {
                                            if (gdSecretInput.trim().isNotEmpty()) {
                                                onSaveGdriveSecret(gdSecretInput.trim())
                                                gdSecretInput = ""
                                            }
                                        },
                                    )
                                    if (ui.gdriveHasSecret) {
                                        ActionPill(
                                            label = "Clear",
                                            icon = Icons.Rounded.DeleteOutline,
                                            primary = false,
                                            onClick = onClearGdriveSecret,
                                        )
                                    }
                                }
                                Spacer(Modifier.height(6.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    TextButton(onClick = { onOpenUrl(com.oniolivvs.musicplayer.data.GoogleDriveSyncClient.GDRIVE_CONSOLE_URL) }) {
                                        Text("Cloud Console", color = p.accent2, fontSize = 12.sp)
                                    }
                                    TextButton(onClick = { onOpenUrl(com.oniolivvs.musicplayer.data.GoogleDriveSyncClient.GDRIVE_ENABLE_API_URL) }) {
                                        Text("Enable Drive API", color = p.accent2, fontSize = 12.sp)
                                    }
                                }
                            }
                        }
                    }
                    item {
                        GlassCard(title = "GitHub Gist (Private Backup)") {
                            Text(
                                "Private GitHub Gist (`music-player-sync.json`). Token encrypted in Android Keystore.",
                                style = MaterialTheme.typography.bodySmall,
                                color = p.tx2,
                            )
                            Spacer(Modifier.height(10.dp))
                            if (!ui.hasGithubToken) {
                                OutlinedTextField(
                                    value = tokenInput,
                                    onValueChange = { tokenInput = it },
                                    singleLine = true,
                                    visualTransformation = PasswordVisualTransformation(),
                                    label = { Text("GitHub PAT (gist scope)") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Spacer(Modifier.height(8.dp))
                                ActionPill(
                                    label = "Save Token",
                                    icon = Icons.Rounded.Key,
                                    primary = true,
                                    modifier = Modifier.fillMaxWidth(),
                                    onClick = {
                                        if (tokenInput.trim().isNotEmpty()) {
                                            onSaveGithubToken(tokenInput.trim())
                                            tokenInput = ""
                                        }
                                    },
                                )
                            } else {
                                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                    ActionPill(
                                        label = if (ui.syncing) "Syncing…" else "Sync Now",
                                        icon = Icons.Rounded.CloudSync,
                                        primary = true,
                                        modifier = Modifier.weight(1f),
                                        onClick = onSyncNow,
                                    )
                                    ActionPill(
                                        label = "Disconnect",
                                        icon = Icons.Rounded.DeleteOutline,
                                        primary = false,
                                        onClick = onClearGithubToken,
                                    )
                                }
                            }
                        }
                    }
                    item {
                        GlassCard(title = "Android App Updates & About") {
                            Text(
                                "Music Player Android v${BuildConfig.VERSION_NAME} (code ${BuildConfig.VERSION_CODE})",
                                color = p.tx1,
                                style = MaterialTheme.typography.titleMedium,
                            )
                            Text(
                                "Media3 ExoPlayer + HLS · Native Kotlin Innertube · Spotify Importer · LRCLIB",
                                color = p.tx2,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Spacer(Modifier.height(10.dp))
                            ActionPill(
                                label = if (ui.updateChecking) "Checking GitHub…" else "Check for Android Updates",
                                icon = Icons.Rounded.SystemUpdate,
                                primary = false,
                                modifier = Modifier.fillMaxWidth(),
                                onClick = onCheckUpdate,
                            )
                            ui.updateInfo?.let { rel ->
                                Spacer(Modifier.height(8.dp))
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            if (rel.isNewer) "Update ready: ${rel.tag}" else "Up to date (${rel.tag})",
                                            color = if (rel.isNewer) p.good else p.tx2,
                                            style = MaterialTheme.typography.bodyMedium,
                                        )
                                        if (rel.apkSize > 0L) {
                                            Text("APK size: ${formatBytes(rel.apkSize)}", color = p.tx3, style = MaterialTheme.typography.bodySmall)
                                        }
                                    }
                                    if (rel.apkUrl.isNotBlank()) {
                                        ActionPill(
                                            label = "Download",
                                            icon = Icons.Rounded.Download,
                                            primary = rel.isNewer,
                                            onClick = { onOpenUrl(rel.apkUrl) },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (confirmResetStats) {
        AlertDialog(
            onDismissRequest = { confirmResetStats = false },
            containerColor = p.bg1,
            titleContentColor = p.tx1,
            textContentColor = p.tx2,
            title = { Text("Reset listening stats?") },
            text = { Text("This clears all play counts, daily history, and recently played records on this device (and updates Cloud Sync reset timestamp).") },
            confirmButton = {
                TextButton(onClick = { confirmResetStats = false; onResetStats() }) {
                    Text("Reset", color = p.bad)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmResetStats = false }) {
                    Text("Cancel", color = p.tx2)
                }
            },
        )
    }
}

@Composable
private fun StatKpiCard(
    label: String,
    value: String,
    sub: String = "",
    progress: Float? = null,
    modifier: Modifier = Modifier,
) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(14.dp)
    Column(
        modifier = modifier
            .clip(shape)
            .background(p.bg1.copy(alpha = 0.85f))
            .border(1.dp, p.border, shape)
            .padding(12.dp),
    ) {
        Text(value, color = p.accent2, fontFamily = JetBrainsMonoFamily, fontSize = 20.sp)
        Spacer(Modifier.height(2.dp))
        Text(label, color = p.tx1, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (sub.isNotBlank()) {
            Text(sub, color = p.tx3, style = MaterialTheme.typography.bodySmall.copy(fontSize = 11.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (progress != null) {
            Spacer(Modifier.height(6.dp))
            LinearProgressIndicator(
                progress = { progress.coerceIn(0f, 1f) },
                modifier = Modifier.fillMaxWidth().height(4.dp).clip(RoundedCornerShape(99.dp)),
                color = p.accent2,
                trackColor = p.bg3,
            )
        }
    }
}

@Composable
private fun LeaderboardCard(
    title: String,
    rows: List<StatLeaderboardRow>,
    showArt: Boolean,
    onRowClick: (StatLeaderboardRow) -> Unit,
) {
    GlassCard(title = title) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            rows.forEachIndexed { idx, row ->
                LeaderboardRowView(index = idx, row = row, showArt = showArt, onClick = { onRowClick(row) })
            }
        }
    }
}

@Composable
private fun LeaderboardRowView(
    index: Int,
    row: StatLeaderboardRow,
    showArt: Boolean,
    onClick: () -> Unit,
) {
    val p = LocalMusicPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable(onClick = onClick)
            .padding(vertical = 3.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            "#${index + 1}",
            color = if (index < 3) p.accent2 else p.tx3,
            fontFamily = JetBrainsMonoFamily,
            fontSize = 12.sp,
            modifier = Modifier.width(28.dp),
        )
        if (showArt) {
            TrackArtwork(artworkUri = row.artworkUri, size = 34.dp, cornerRadius = 7.dp)
            Spacer(Modifier.width(10.dp))
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(row.label, color = p.tx1, style = MaterialTheme.typography.titleMedium.copy(fontSize = 13.5.sp), maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (row.sub.isNotBlank()) {
                Text(row.sub, color = p.tx2, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Spacer(Modifier.width(8.dp))
        Column(horizontalAlignment = Alignment.End) {
            Text("${row.plays}×", color = p.tx1, fontFamily = JetBrainsMonoFamily, fontSize = 12.sp)
            if (row.secs > 0.0) {
                Text(formatTotalMinutes(row.secs), color = p.tx3, fontFamily = JetBrainsMonoFamily, fontSize = 10.sp)
            }
        }
    }
}

@Composable
private fun GlassCard(title: String, content: @Composable () -> Unit) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(p.bg1.copy(alpha = 0.85f))
            .border(1.dp, p.border, shape)
            .padding(14.dp),
    ) {
        Text(title, color = p.tx1, style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(10.dp))
        content()
    }
}

@Composable
private fun SettingToggle(
    title: String,
    subtitle: String,
    checked: Boolean,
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
            Text(title, color = p.tx1, style = MaterialTheme.typography.bodyMedium)
            Text(subtitle, color = p.tx2, style = MaterialTheme.typography.bodySmall)
        }
        Spacer(Modifier.width(8.dp))
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color(0xFF0A0B0F),
                checkedTrackColor = p.accent2,
            ),
        )
    }
}
