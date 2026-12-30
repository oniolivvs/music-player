package com.oniolivvs.musicplayer

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.PickVisualMediaRequest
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
import com.oniolivvs.musicplayer.data.GoogleDriveSyncClient
import com.oniolivvs.musicplayer.model.AppTab
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.todayDayKey
import com.oniolivvs.musicplayer.ui.MusicViewModel
import com.oniolivvs.musicplayer.ui.components.AddToPlaylistSheet
import com.oniolivvs.musicplayer.ui.components.AlternativeSourceSheet
import com.oniolivvs.musicplayer.ui.components.BlurredArtworkBackdrop
import com.oniolivvs.musicplayer.ui.components.CreatePlaylistDialog
import com.oniolivvs.musicplayer.ui.components.DuplicateCleanerSheet
import com.oniolivvs.musicplayer.ui.components.MiniPlayerBar
import com.oniolivvs.musicplayer.ui.components.SpeedAndSleepSheet
import com.oniolivvs.musicplayer.ui.components.TrackOptionsSheet
import com.oniolivvs.musicplayer.ui.components.UniversalImportSheet
import com.oniolivvs.musicplayer.ui.screens.LibraryScreen
import com.oniolivvs.musicplayer.ui.screens.NowPlayingOverlay
import com.oniolivvs.musicplayer.ui.screens.PlaylistsScreen
import com.oniolivvs.musicplayer.ui.screens.StatsSettingsScreen
import com.oniolivvs.musicplayer.ui.screens.YouTubeScreen
import com.oniolivvs.musicplayer.ui.theme.LocalMusicPalette
import com.oniolivvs.musicplayer.ui.theme.MusicPlayerTheme

class MainActivity : ComponentActivity() {
    private val vm: MusicViewModel by viewModels()

    override fun onResume() {
        super.onResume()
        GoogleDriveSyncClient.setAppForeground(true)
    }

    override fun onPause() {
        GoogleDriveSyncClient.setAppForeground(false)
        super.onPause()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            val ui by vm.ui.collectAsState()
            val player by vm.playerState.collectAsState()

            MusicPlayerTheme(
                palette = ui.palette,
                fontFamilyKey = ui.settings.fontFamily,
            ) {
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

    // SAF launchers for Portable Backup v2 Export/Import & Custom Wallpaper
    val exportBackupLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json")
    ) { uri -> uri?.let(vm::exportBackupToUri) }

    val importBackupLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri -> uri?.let(vm::importBackupFromUri) }

    val wallpaperPickerLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia()
    ) { uri -> if (uri != null) vm.setCustomWallpaper(uri) }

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
    var showSpeedSleep by remember { mutableStateOf(false) }

    Box(modifier = Modifier.fillMaxSize()) {
        BlurredArtworkBackdrop(
            artworkUri = player.currentTrack?.artworkUri,
            enabled = ui.settings.artworkTheme,
            customWallpaperPath = ui.settings.bgImage,
            blurRadius = ui.settings.bgBlur,
            dimPercent = ui.settings.bgDim,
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
                        onToggleRecentOnly = vm::toggleRecentFilter,
                        onOpenImport = vm::openImportModal,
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
                        onOpenImport = vm::openImportModal,
                        onRefreshFeed = vm::reloadYouTubeFeed,
                        onSetViewMode = vm::setYouTubeView,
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
                        onOpenImport = vm::openImportModal,
                        onOpenMergePlaylists = vm::openMergePlaylists,
                        onToggleFollow = vm::toggleFollowPlaylist,
                        onCheckFollowedNow = { vm.checkFollowedPlaylistsNow(silent = false) },
                        onDownloadPlaylistOffline = vm::downloadPlaylistOffline,
                        onTogglePlaylistFavorite = vm::togglePlaylistFavorite,
                    )

                    AppTab.MORE -> StatsSettingsScreen(
                        ui = ui,
                        player = player,
                        onPlayTrackPath = vm::playTrackByPath,
                        onFilterArtist = vm::filterLibraryByArtist,
                        onOpenPlaylist = { id ->
                            vm.openPlaylist(id)
                            vm.selectTab(AppTab.PLAYLISTS)
                        },
                        onResetStats = vm::resetListeningStats,
                        onSetTheme = vm::setTheme,
                        onSetAccent = vm::setAccent,
                        onSetFontFamily = vm::setFontFamily,
                        onSetArtworkTheme = vm::setArtworkTheme,
                        onPickWallpaper = {
                            wallpaperPickerLauncher.launch(
                                PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
                            )
                        },
                        onClearWallpaper = { vm.setCustomWallpaper(null) },
                        onSetBgBlur = vm::setBgBlur,
                        onSetBgDim = vm::setBgDim,
                        onSetCompactRows = vm::setCompactRows,
                        onSetRecoEnabled = vm::setRecoEnabled,
                        onSetNormalize = vm::setNormalize,
                        onSetResumePlayback = vm::setResumePlayback,
                        onSetContinueWithLibrary = vm::setContinueWithLibrary,
                        onSetShuffleDefault = vm::setShuffleDefault,
                        onSetRepeatDefault = vm::setRepeatDefault,
                        onSetPlaybackSpeed = vm::setPlaybackSpeed,
                        onSetSleepTimer = vm::setSleepTimer,
                        onSetAutoLyrics = vm::setAutoLyrics,
                        onSetLyricsSaveLocal = vm::setLyricsSaveLocal,
                        onSetLyricsLrclib = vm::setLyricsLrclib,
                        onSetLyricsYoutubeCaptions = vm::setLyricsYoutubeCaptions,
                        onSetLyricsLanguage = vm::setLyricsLanguage,
                        onSetDownloadQuality = vm::setDownloadQuality,
                        onSetAutoSaveImports = vm::setAutoSaveImports,
                        onSetAutoFollowImports = vm::setAutoFollowImports,
                        onSetAutoDownloadFollows = vm::setAutoDownloadFollows,
                        onOpenImport = vm::openImportModal,
                        onCheckFollowedNow = { vm.checkFollowedPlaylistsNow(silent = false) },
                        onSaveSpotifyCreds = vm::saveSpotifyCredentials,
                        onClearSpotifyCreds = vm::clearSpotifyCredentials,
                        onRescanLocal = {
                            if (!hasAudioPerm) {
                                permLauncher.launch(arrayOf(audioPerm))
                            } else {
                                vm.rescanLocalLibrary(silent = false)
                            }
                        },
                        onScanDuplicates = vm::scanDuplicateFiles,
                        onScanSmartDuplicates = { vm.openSmartDuplicates(null) },
                        onSetPlaylistDedupOnAdd = vm::setPlaylistDedupOnAdd,
                        onCleanPartials = vm::cleanPartialDownloads,
                        onSetShowBlocked = vm::setShowBlocked,
                        onUnblockTrack = vm::unblockTrack,
                        onExportBackup = {
                            exportBackupLauncher.launch("music-player-backup-${todayDayKey()}.json")
                        },
                        onImportBackup = {
                            importBackupLauncher.launch(arrayOf("application/json", "text/plain", "*/*"))
                        },
                        onCreateSnapshot = vm::createLocalSnapshotNow,
                        onRestoreSnapshot = vm::restoreLocalSnapshot,
                        onSaveGithubToken = vm::saveGithubToken,
                        onClearGithubToken = vm::clearGithubToken,
                        onSetSyncAuto = vm::setSyncAuto,
                        onSetGdriveEnabled = vm::setGdriveEnabled,
                        onSetGdriveClientId = vm::setGdriveClientId,
                        onSetGdriveFolderName = vm::setGdriveFolderName,
                        onSaveGdriveSecret = vm::saveGdriveClientSecret,
                        onClearGdriveSecret = vm::clearGdriveClientSecret,
                        onConnectGdrive = vm::connectGoogleDrive,
                        onCancelGdriveAuth = vm::cancelGoogleDriveAuth,
                        onDisconnectGdrive = vm::disconnectGoogleDrive,
                        onSyncNow = { vm.syncNow(silent = false) },
                        onCheckUpdate = vm::checkAndroidUpdate,
                        onOpenUrl = { url ->
                            runCatching {
                                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                            }
                        },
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
                onFindAlternative = vm::openAlternativePicker,
                onOpenSpeedAndSleep = { showSpeedSleep = true },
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

    // Universal Import Modal (Spotify + YouTube + YT Music + Shorts + Text)
    if (ui.importModalOpen) {
        UniversalImportSheet(
            playlists = ui.playlists,
            defaultSaveLocal = ui.settings.autoSaveImports,
            defaultFollow = ui.settings.autoFollowImports,
            defaultAutoDownloadFollow = ui.settings.autoDownloadFollows,
            progress = ui.importProgress,
            onDismiss = vm::dismissImportModal,
            onStartImport = vm::startUniversalImport,
        )
    }

    // Alternative Source Picker Sheet
    ui.altPicker?.let { alt ->
        AlternativeSourceSheet(
            state = alt,
            onDismiss = vm::dismissAlternativePicker,
            onPick = { chosen -> vm.applyAlternativeSource(alt.sourcePath, chosen) },
        )
    }

    // Anti-Duplicates Center Sheet (Exact SHA-256 + Advanced Hybrid Same-Song)
    if (ui.duplicatesOpen) {
        DuplicateCleanerSheet(
            activeTab = ui.duplicatesTab,
            loading = ui.duplicatesLoading,
            groups = ui.duplicateGroups,
            smartLoading = ui.smartDupLoading,
            smartProgressPhase = ui.smartDupProgressPhase,
            smartProgressDone = ui.smartDupProgressDone,
            smartProgressTotal = ui.smartDupProgressTotal,
            smartGroups = ui.smartDupGroups,
            playlists = ui.playlists,
            smartScopePlaylistId = ui.smartDupScopePlaylistId,
            smartIncludeAudioFp = ui.smartDupIncludeAudioFp,
            smartDeleteLocalFiles = ui.smartDupDeleteLocalFiles,
            onSwitchTab = vm::switchDuplicatesTab,
            onDismiss = vm::dismissDuplicates,
            onSelectKeep = vm::selectDuplicateKeep,
            onDeleteDuplicates = vm::deleteDuplicateFiles,
            onSetSmartScope = vm::setSmartDupScope,
            onSetSmartIncludeAudioFp = vm::setSmartDupIncludeAudioFp,
            onSetSmartDeleteLocalFiles = vm::setSmartDupDeleteLocalFiles,
            onRescanSmart = { vm.scanSmartDuplicates() },
            onToggleSmartItem = vm::toggleSmartDupItem,
            onToggleSmartKeepAll = vm::toggleSmartDupGroupKeepAll,
            onPreviewTrack = vm::previewTrackByPath,
            onApplySmartCleanup = vm::executeSmartDuplicateCleanup,
        )
    }

    if (ui.mergePlaylistsOpen) {
        com.oniolivvs.musicplayer.ui.components.MergePlaylistsSheet(
            playlists = ui.playlists,
            onDismiss = vm::dismissMergePlaylists,
            onCreateMerged = vm::executeMergePlaylists,
        )
    }

    ui.playlistDupPrompt?.let { prompt ->
        com.oniolivvs.musicplayer.ui.components.PlaylistDupPromptSheet(
            prompt = prompt,
            onSkip = vm::dismissPlaylistDupPrompt,
            onAddAnyway = { vm.addTrackToPlaylistForce(prompt.playlistId, prompt.candidateTrack) },
            onDeleteDuplicate = vm::confirmPlaylistDupDelete,
        )
    }

    // Speed & Sleep Timer Sheet
    if (showSpeedSleep) {
        SpeedAndSleepSheet(
            currentSpeed = player.playbackSpeed,
            currentSleep = player.sleepTimer,
            sleepRemainingMs = player.sleepRemainingMs,
            onSetSpeed = vm::setPlaybackSpeed,
            onSetSleep = vm::setSleepTimer,
            onDismiss = { showSpeedSleep = false },
        )
    }

    // Shared Track Options Bottom Sheet
    optionsTrack?.let { tr ->
        val localMatch = ui.localTracks.firstOrNull { it.path == tr.path && it.localFile.isNotBlank() }
        val isOffline = localMatch != null
        val isBlocked = ui.isBlocked(tr.path)
        TrackOptionsSheet(
            track = tr,
            isFavorite = ui.favorites.isFavorite(tr.path),
            isBlocked = isBlocked,
            onDismiss = { optionsTrack = null },
            onPlayNow = { vm.playSingleTrack(tr) },
            onPlayNext = { vm.playNext(tr) },
            onAddToQueue = { vm.addToQueue(tr) },
            onToggleFavorite = { vm.toggleFavorite(tr) },
            onAddToPlaylist = { addToPlTrack = tr },
            onFindAlternative = { vm.openAlternativePicker(tr) },
            onDownloadOffline = if (tr.videoId != null && !isOffline) {
                { vm.downloadTrackOffline(tr) }
            } else null,
            onDeleteOffline = if (localMatch != null) {
                { vm.deleteOfflineFile(localMatch) }
            } else null,
            onShowLyrics = {
                vm.playSingleTrack(tr)
                vm.loadLyrics(tr, forceRefresh = false)
                vm.setNowPlayingOpen(true)
            },
            onToggleBlock = {
                if (isBlocked) vm.unblockTrack(tr.path) else vm.blockTrack(tr)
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
