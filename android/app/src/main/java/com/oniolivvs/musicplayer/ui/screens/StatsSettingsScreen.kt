package com.oniolivvs.musicplayer.ui.screens

import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.oniolivvs.musicplayer.BuildConfig
import com.oniolivvs.musicplayer.model.normKey
import com.oniolivvs.musicplayer.ui.MainUiState
import com.oniolivvs.musicplayer.ui.components.TrackArtwork
import com.oniolivvs.musicplayer.ui.theme.AccentPresets
import com.oniolivvs.musicplayer.ui.theme.JetBrainsMonoFamily
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

@Composable
fun StatsSettingsScreen(
    ui: MainUiState,
    onSetArtworkTheme: (Boolean) -> Unit,
    onSetNormalize: (Boolean) -> Unit,
    onSetAutoLyrics: (Boolean) -> Unit,
    onSetAccent: (String) -> Unit,
    onRescanLocal: () -> Unit,
    onSaveGithubToken: (String) -> Unit,
    onClearGithubToken: () -> Unit,
    onSyncNow: () -> Unit,
) {
    val p = LocalMusicPalette.current
    var subTab by remember { mutableIntStateOf(0) } // 0 = Stats, 1 = Settings
    var tokenInput by remember { mutableStateOf("") }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = 12.dp, bottom = 148.dp, start = 16.dp, end = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                if (subTab == 0) "Listening Stats" else "Settings & Sync",
                style = MaterialTheme.typography.headlineLarge,
                color = p.tx1,
            )
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChipPill(label = "Stats", selected = subTab == 0, onClick = { subTab = 0 })
                FilterChipPill(label = "Settings & Cloud Sync", selected = subTab == 1, onClick = { subTab = 1 })
            }
        }

        if (subTab == 0) {
            val totalPlays = ui.plays.values.sumOf { it.count }
            val totalSecs = ui.dailyStats.values.sumOf { it.secs }.coerceAtLeast(ui.plays.values.sumOf { it.secs })
            val hours = totalSecs / 3600.0
            val idx = ui.trackIndex

            item {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                    StatKpiCard(
                        label = "Listening",
                        value = if (hours >= 1.0) "%.1fh".format(hours) else "${(totalSecs / 60).toInt()}m",
                        modifier = Modifier.weight(1f),
                    )
                    StatKpiCard(
                        label = "Plays",
                        value = totalPlays.toString(),
                        modifier = Modifier.weight(1f),
                    )
                    StatKpiCard(
                        label = "Library",
                        value = ui.allTracks.size.toString(),
                        modifier = Modifier.weight(1f),
                    )
                }
            }

            // 14-day listening activity chart
            item {
                GlassCard(title = "Last 14 days (minutes)") {
                    val today = LocalDate.now(ZoneOffset.UTC)
                    val days = (13 downTo 0).map { offset ->
                        val key = today.minusDays(offset.toLong()).format(DateTimeFormatter.ISO_LOCAL_DATE)
                        val mins = ((ui.dailyStats[key]?.secs ?: 0.0) / 60.0).toFloat()
                        key.takeLast(2) to mins
                    }
                    val maxMins = (days.maxOfOrNull { it.second } ?: 1f).coerceAtLeast(1f)
                    Canvas(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(110.dp)
                            .padding(top = 8.dp),
                    ) {
                        val barSlot = size.width / days.size
                        val barW = (barSlot * 0.58f).coerceAtLeast(6f)
                        days.forEachIndexed { i, (_, mins) ->
                            val frac = (mins / maxMins).coerceIn(0.04f, 1f)
                            val h = size.height * frac
                            val x = i * barSlot + (barSlot - barW) / 2f
                            drawRoundRect(
                                color = if (mins > 0f) p.accent2 else p.bg3,
                                topLeft = Offset(x, size.height - h),
                                size = Size(barW, h),
                                cornerRadius = CornerRadius(6f, 6f),
                            )
                        }
                    }
                }
            }

            // Top played tracks
            item {
                val top = ui.plays.entries
                    .filter { it.value.count > 0 }
                    .sortedByDescending { it.value.count }
                    .take(8)
                GlassCard(title = "Top Tracks") {
                    if (top.isEmpty()) {
                        Text("Play some music to build your personal charts.", color = p.tx3, style = MaterialTheme.typography.bodySmall)
                    } else {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            top.forEachIndexed { rank, (path, stat) ->
                                val tr = idx[normKey(path)]
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(
                                        "#${rank + 1}",
                                        color = p.accent2,
                                        fontFamily = JetBrainsMonoFamily,
                                        fontSize = 12.sp,
                                        modifier = Modifier.width(28.dp),
                                    )
                                    TrackArtwork(artworkUri = tr?.artworkUri, size = 38.dp, cornerRadius = 8.dp)
                                    Spacer(Modifier.width(10.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            tr?.displayTitle ?: path.substringAfterLast('/'),
                                            color = p.tx1,
                                            style = MaterialTheme.typography.titleMedium.copy(fontSize = 13.5.sp),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            tr?.displayArtist ?: "",
                                            color = p.tx2,
                                            style = MaterialTheme.typography.bodySmall,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Text(
                                        "${stat.count}×",
                                        color = p.tx2,
                                        fontFamily = JetBrainsMonoFamily,
                                        fontSize = 12.sp,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // Appearance & Playback settings
            item {
                GlassCard(title = "Appearance & Audio") {
                    SettingToggle(
                        title = "Dynamic Artwork Theme",
                        subtitle = "Tint surfaces and accents from the playing cover art",
                        checked = ui.settings.artworkTheme,
                        onCheckedChange = onSetArtworkTheme,
                    )
                    SettingToggle(
                        title = "Audio Normalization",
                        subtitle = "Gentle loudness leveling via Android LoudnessEnhancer",
                        checked = ui.settings.normalizeDefault,
                        onCheckedChange = onSetNormalize,
                    )
                    SettingToggle(
                        title = "Auto-load Synced Lyrics",
                        subtitle = "Fetch synchronized LRC lyrics from LRCLIB on track start",
                        checked = ui.settings.autoLyrics,
                        onCheckedChange = onSetAutoLyrics,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text("Fallback Accent", color = p.tx2, style = MaterialTheme.typography.labelMedium)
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
                }
            }

            // GitHub Gist Cloud Sync (1:1 compatible with Music Player Windows!)
            item {
                GlassCard(title = "Cloud Sync (PC ↔ Android via GitHub Gist)") {
                    Text(
                        "Shares playlists, saved YouTube tracks, favorites & daily listening stats with Music Player Desktop (`music-player-sync.json`). Token is encrypted inside Android Keystore.",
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

            // Local storage & version info
            item {
                GlassCard(title = "Device Library & About") {
                    ActionPill(
                        label = "Rescan Device Audio",
                        icon = Icons.Rounded.Refresh,
                        primary = false,
                        modifier = Modifier.fillMaxWidth(),
                        onClick = onRescanLocal,
                    )
                    Spacer(Modifier.height(10.dp))
                    Text(
                        "Music Player Android v${BuildConfig.VERSION_NAME} · Media3 ExoPlayer · Pure Kotlin",
                        color = p.tx3,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }
}

@Composable
private fun StatKpiCard(label: String, value: String, modifier: Modifier = Modifier) {
    val p = LocalMusicPalette.current
    val shape = RoundedCornerShape(14.dp)
    Column(
        modifier = modifier
            .clip(shape)
            .background(p.bg1.copy(alpha = 0.85f))
            .border(1.dp, p.border, shape)
            .padding(14.dp),
    ) {
        Text(value, color = p.accent2, fontFamily = JetBrainsMonoFamily, fontSize = 20.sp)
        Spacer(Modifier.height(2.dp))
        Text(label, color = p.tx2, style = MaterialTheme.typography.bodySmall)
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
            .padding(vertical = 6.dp),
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
