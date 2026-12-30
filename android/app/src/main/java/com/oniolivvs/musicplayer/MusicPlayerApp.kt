package com.oniolivvs.musicplayer

import android.app.Application
import com.oniolivvs.musicplayer.data.CloudSyncManager
import com.oniolivvs.musicplayer.data.GoogleDriveSyncClient
import com.oniolivvs.musicplayer.data.LocalLibraryScanner
import com.oniolivvs.musicplayer.data.LyricsRepository
import com.oniolivvs.musicplayer.data.MusicStore
import com.oniolivvs.musicplayer.data.SpotifyImporter
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import java.io.File

class MusicPlayerApp : Application() {
    val httpClient by lazy { YouTubeClient.defaultOkHttp() }
    val youTubeClient by lazy { YouTubeClient(httpClient) }
    val spotifyImporter by lazy { SpotifyImporter(httpClient) }
    val store by lazy { MusicStore(this) }
    val scanner by lazy { LocalLibraryScanner(this) }
    val lyricsRepository by lazy { LyricsRepository(File(filesDir, "lyrics"), httpClient) }
    val cloudSyncManager by lazy { CloudSyncManager(httpClient) }
    val googleDriveSyncClient by lazy { GoogleDriveSyncClient(httpClient) }
}
