package com.oniolivvs.musicplayer

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.oniolivvs.musicplayer.model.AppTab
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.ui.MusicViewModel
import com.oniolivvs.musicplayer.ui.components.AddToPlaylistSheet
import com.oniolivvs.musicplayer.ui.components.BlurredArtworkBackdrop
import com.oniolivvs.musicplayer.ui.components.CreatePlaylistDialog
import com.oniolivvs.musicplayer.ui.components.MiniPlayerBar
import com.oniolivvs.musicplayer.ui.components.TrackOptionsSheet
import com.oniolivvs.musicplayer.ui.screens.LibraryScreen
import com.oniolivvs.musicplayer.ui.screens.NowPlayingOverlay
import com.oniolivvs.musicplayer.ui.screens.PlaylistsScreen
import com.oniolivvs.musicplayer.ui.screens.StatsSettingsScreen
import com.oniolivvs.musicplayer.ui.screens.YouTubeScreen
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette
import com.oniolivvs.musicplayer.ui.theme.MusicPlayerTheme

class MainActivity : ComponentActivity() {
    private val vm: MusicViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            val ui by vm.ui.collectAsState()
            val player by vm.playerState.collectAsState()

            MusicPlayerTheme(palette = ui.palette) {
                MusicPlayerRoot(vm = vm, ui = ui, player = player)
            }
        }
    }
}

@Composable
private fun MusicPlayerRoot(
    vm: MusicViewModel,
    ui: com.oniolivvs.musicplayer.ui.MainUiState,
    player: com.oniolivvs.musicplayer.player.PlayerUiState,
) {
    val context = LocalContext.current
    val p = LocalMusicPalette.current

    val audioPerm = if (Build.VERSION.SDK_INT >= 33) {
        Manifest.permission.READ_MEDIA_AUDIO
    } else {
        Manifest.permission.READ_EXTERNAL_STORAGE
    }
    var hasAudioPerm by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, audioPerm) == PackageManager.PERMISSION_GRANTED
        )
    }

    val permLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) { results ->
        if (results[audioPerm] == true) {
            hasAudioPerm = true
            vm.rescanLocalLibrary()
        }
    }

    // Request notification permission on API 33+ once so Media3 background playback notification appears
    LaunchedEffect(Unit) {
        val toAsk = buildList {
            if (!hasAudioPerm) add(audioPerm)
            if (Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        if (toAsk.isNotEmpty()) {
            permLauncher.launch(toAsk.toTypedArray())
        }
    }

    var optionsTrack by remember { mutableStateOf<Track?>(null) }
    var addToPlTrack by remember { mutableStateOf<Track?>(null) }
    var createPlForTrack by remember { mutableStateOf<Track?>(null) }

    Box(modifier = Modifier.fillMaxSize()) {
        BlurredArtworkBackdrop(
            artworkUri = player.currentTrack?.artworkUri,
            enabled = ui.settings.artworkTheme,
        )

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding(),
        ) {
            Box(modifier = Modifier.weight(1f)) {
                when (ui.activeTab) {
                    AppTab.LIBRARY -> LibraryScreen(
                        ui = ui,
                        player = player,
                        hasAudioPermission = hasAudioPerm,
                        onRequestPermission = { permLauncher.launch(arrayOf(audioPerm)) },
                        onQueryChange = vm::setLibraryQuery,
                        onSortChange = vm::setSortMode,
                        onToggleFavoritesOnly = vm::toggleFavoritesFilter,
                        onRescan = { vm.rescanLocalLibrary(silent = false) },
                        onPlayTracks = vm::playList,
                        onToggleFavorite = vm::toggleFavorite,
                        onTrackOptions = { optionsTrack = it },
                        onOpenYouTube = { vm.selectTab(AppTab.YOUTUBE) },
                    )

                    AppTab.YOUTUBE -> YouTubeScreen(
                        ui = ui,
                        player = player,
                        onQueryChange = vm::setYouTubeQuery,
                        onSearch = vm::searchYouTube,
                        onPlayTracks = { list, idx -> vm.playList(list, idx, shuffle = false) },
                        onDownloadOffline = vm::downloadTrackOffline,
                        onSaveTrack = vm::saveOnlineTrackToLibrary,
                        onTrackOptions = { optionsTrack = it },
                        onPreviewPlaylist = vm::previewYouTubePlaylist,
                        onDismissPlaylistPreview = vm::dismissPlaylistPreview,
                        onImportPlaylist = vm::importPreviewedPlaylist,
                    )

                    AppTab.PLAYLISTS -> PlaylistsScreen(
                        ui = ui,
                        player = player,
                        onSelectPlaylist = vm::openPlaylist,
                        onCreatePlaylist = { vm.createPlaylist(it) },
                        onRenamePlaylist = vm::renamePlaylist,
                        onDeletePlaylist = vm::deletePlaylist,
                        onMoveTrack = vm::moveTrackInPlaylist,
                        onRemoveTrack = vm::removeTrackFromPlaylist,
                        onPlayTracks = vm::playList,
                    )

                    AppTab.MORE -> StatsSettingsScreen(
                        ui = ui,
                        onSetArtworkTheme = vm::setArtworkTheme,
                        onSetNormalize = vm::setNormalize,
                        onSetAutoLyrics = vm::setAutoLyrics,
                        onSetAccent = vm::setAccent,
                        onRescanLocal = {
                            if (!hasAudioPerm) {
                                permLauncher.launch(arrayOf(audioPerm))
                            } else {
                                vm.rescanLocalLibrary(silent = false)
                            }
                        },
                        onSaveGithubToken = vm::saveGithubToken,
                        onClearGithubToken = vm::clearGithubToken,
                        onSyncNow = vm::syncNowWithGithub,
                    )
                }

                // Floating Mini-Player + Bottom Nav docked cleanly at the bottom
                Column(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth(),
                ) {
                    MiniPlayerBar(
                        playerState = player,
                        onExpand = { vm.setNowPlayingOpen(true) },
                        onTogglePlay = vm.playerController::togglePlayPause,
                        onSkipNext = vm.playerController::skipNext,
                    )
                    GlassBottomBar(
                        activeTab = ui.activeTab,
                        onSelect = vm::selectTab,
                    )
                }
            }
        }

        // Full-Screen Now Playing Overlay
        AnimatedVisibility(
            visible = ui.nowPlayingOpen && player.currentTrack != null,
            enter = slideInVertically { it } + fadeIn(),
            exit = slideOutVertically { it } + fadeOut(),
        ) {
            NowPlayingOverlay(
                ui = ui,
                player = player,
                onDismiss = { vm.setNowPlayingOpen(false) },
                onTogglePlay = vm.playerController::togglePlayPause,
                onSkipNext = vm.playerController::skipNext,
                onSkipPrev = vm.playerController::skipPrev,
                onSeekTo = vm.playerController::seekTo,
                onToggleShuffle = vm.playerController::toggleShuffle,
                onCycleRepeat = vm.playerController::cycleRepeatMode,
                onToggleFavorite = vm::toggleFavorite,
                onAddToPlaylist = { addToPlTrack = it },
                onDownloadOffline = vm::downloadTrackOffline,
                onJumpQueue = vm.playerController::jumpToQueueIndex,
                onRemoveQueue = vm.playerController::removeQueueIndex,
                onReloadLyrics = { vm.loadLyrics(it, forceRefresh = true) },
                onRetryPlayback = vm.playerController::retryCurrentTrack,
            )
        }

        // Toast pill at top
        AnimatedVisibility(
            visible = ui.toastMessage != null,
            enter = fadeIn(),
            exit = fadeOut(),
            modifier = Modifier
                .align(Alignment.TopCenter)
                .statusBarsPadding()
                .padding(top = 12.dp, start = 20.dp, end = 20.dp),
        ) {
            val shape = RoundedCornerShape(12.dp)
            Text(
                text = ui.toastMessage.orEmpty(),
                color = p.tx1,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier
                    .clip(shape)
                    .background(p.bg1.copy(alpha = 0.96f))
                    .border(1.dp, p.accent2.copy(alpha = 0.6f), shape)
                    .padding(horizontal = 14.dp, vertical = 9.dp),
            )
        }
    }

    // Shared Track Options Bottom Sheet
    optionsTrack?.let { tr ->
        val isOffline = ui.localTracks.any { it.path == tr.path && it.localFile.isNotBlank() }
        TrackOptionsSheet(
            track = tr,
            isFavorite = ui.favorites.isFavorite(tr.path),
            onDismiss = { optionsTrack = null },
            onPlayNow = { vm.playSingleTrack(tr) },
            onPlayNext = { vm.playNext(tr) },
            onToggleFavorite = { vm.toggleFavorite(tr) },
            onAddToPlaylist = { addToPlTrack = tr },
            onDownloadOffline = if (tr.videoId != null && !isOffline) {
                { vm.downloadTrackOffline(tr) }
            } else null,
            onShowLyrics = {
                vm.playSingleTrack(tr)
                vm.loadLyrics(tr, forceRefresh = false)
                vm.setNowPlayingOpen(true)
            },
        )
    }

    // Shared Add-to-Playlist Sheet
    addToPlTrack?.let { tr ->
        AddToPlaylistSheet(
            playlists = ui.playlists,
            onDismiss = { addToPlTrack = null },
            onSelectPlaylist = { pl -> vm.addTrackToPlaylist(pl.id, tr) },
            onCreateNew = { createPlForTrack = tr },
        )
    }

    // Create Playlist & immediately include track
    createPlForTrack?.let { tr ->
        CreatePlaylistDialog(
            onDismiss = { createPlForTrack = null },
            onConfirm = { name -> vm.createPlaylist(name, initialTracks = listOf(tr)) },
        )
    }
}

@Composable
private fun GlassBottomBar(
    activeTab: AppTab,
    onSelect: (AppTab) -> Unit,
) {
    val p = LocalMusicPalette.current
    val items: List<Pair<AppTab, ImageVector>> = listOf(
        AppTab.LIBRARY to Icons.Rounded.LibraryMusic,
        AppTab.YOUTUBE to Icons.Rounded.PlayCircle,
        AppTab.PLAYLISTS to Icons.AutoMirrored.Rounded.QueueMusic,
        AppTab.MORE to Icons.Rounded.BarChart,
    )
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(p.bg0.copy(alpha = 0.96f))
            .navigationBarsPadding(),
    ) {
        HorizontalDivider(color = p.border, thickness = 1.dp)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceAround,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for ((tab, icon) in items) {
                val selected = tab == activeTab
                val shape = RoundedCornerShape(12.dp)
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .clip(shape)
                        .background(if (selected) p.accent.copy(alpha = 0.18f) else Color.Transparent)
                        .clickable { onSelect(tab) }
                        .padding(vertical = 6.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Icon(
                        imageVector = icon,
                        contentDescription = tab.label,
                        tint = if (selected) p.accent2 else p.tx3,
                        modifier = Modifier.size(22.dp),
                    )
                    Spacer(Modifier.height(2.dp))
                    Text(
                        text = tab.label,
                        color = if (selected) p.tx1 else p.tx3,
                        style = MaterialTheme.typography.labelMedium.copy(fontSize = 11.sp),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
