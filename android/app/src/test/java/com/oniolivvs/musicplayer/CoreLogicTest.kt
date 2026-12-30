package com.oniolivvs.musicplayer

import com.oniolivvs.musicplayer.data.CloudSyncManager
import com.oniolivvs.musicplayer.data.GoogleDriveSyncClient
import com.oniolivvs.musicplayer.data.LyricsRepository
import com.oniolivvs.musicplayer.data.SmartDuplicateDetector
import com.oniolivvs.musicplayer.data.SpotifyImporter
import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.ImportUrlKind
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.PortableBackup
import com.oniolivvs.musicplayer.model.SmartTrackInput
import com.oniolivvs.musicplayer.model.SpotifyExtTrack
import com.oniolivvs.musicplayer.model.SyncSnapshot
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.classifyImportUrl
import com.oniolivvs.musicplayer.model.formatDuration
import com.oniolivvs.musicplayer.model.ytIdForPath
import com.oniolivvs.musicplayer.player.YouTubeDataSource
import com.oniolivvs.musicplayer.youtube.YouTubeClient
import java.net.InetAddress
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreLogicTest {
    private val json = Json { ignoreUnknownKeys = true; isLenient = true }

    @Test
    fun lrcParserHandlesMultiTagAndActiveIndex() {
        val raw = """
            [ar:25-ji]
            [00:12.50]あの夏のいつかは
            [00:05.00][00:25.100]Chorus line
            [00:18.00]
            [01:02.05]Final line
        """.trimIndent()
        val lines = LyricsRepository.parseLrc(raw)
        assertEquals(4, lines.size)
        assertEquals(5_000L, lines[0].timeMs)
        assertEquals("Chorus line", lines[0].text)
        assertEquals(12_500L, lines[1].timeMs)
        assertEquals(25_100L, lines[2].timeMs)
        assertEquals(62_050L, lines[3].timeMs)

        assertEquals(-1, LyricsRepository.activeLineIndex(lines, 1_000L))
        assertEquals(0, LyricsRepository.activeLineIndex(lines, 5_000L))
        assertEquals(1, LyricsRepository.activeLineIndex(lines, 15_000L))
        assertEquals(3, LyricsRepository.activeLineIndex(lines, 90_000L))
    }

    @Test
    fun syncSnapshotMergesWindowsAndAndroidWithoutDoubleCounting() {
        val windowsSnap = SyncSnapshot(
            version = 1,
            updatedAt = 2000L,
            deviceId = "pc-windows001",
            playlists = listOf(Playlist("pl-1", "Nightcord", listOf("yt:dQw4w9WgXcQ", "yt:abc12345678"))),
            favorites = FavoritesStore(global = listOf("yt:dQw4w9WgXcQ")),
            plays = mapOf("yt:dQw4w9WgXcQ" to PlayStat(count = 5, secs = 900.0, last = 1900L)),
            deviceDaily = mapOf("pc-windows001" to mapOf("2026-12-18" to DailyListeningStat(plays = 5, secs = 900.0))),
            online = mapOf("yt:dQw4w9WgXcQ" to Track(path = "yt:dQw4w9WgXcQ", title = "Song A", artist = "Artist A")),
        )
        val androidSnap = SyncSnapshot(
            version = 1,
            updatedAt = 2100L,
            deviceId = "android-phone1",
            playlists = listOf(
                Playlist("pl-1", "Nightcord", listOf("yt:dQw4w9WgXcQ", "yt:zzz99999999")),
                Playlist("pl-2", "Commute", listOf("yt:zzz99999999")),
            ),
            favorites = FavoritesStore(global = listOf("yt:zzz99999999")),
            plays = mapOf("yt:dQw4w9WgXcQ" to PlayStat(count = 3, secs = 500.0, last = 2100L)),
            deviceDaily = mapOf("android-phone1" to mapOf("2026-12-18" to DailyListeningStat(plays = 2, secs = 360.0))),
            online = mapOf("yt:zzz99999999" to Track(path = "yt:zzz99999999", title = "Song B", artist = "Artist B")),
        )

        val merged = CloudSyncManager.mergeSnapshots(androidSnap, windowsSnap)
        assertEquals(2, merged.playlists.size)
        val pl1 = merged.playlists.first { it.id == "pl-1" }
        assertEquals(listOf("yt:dQw4w9WgXcQ", "yt:zzz99999999", "yt:abc12345678"), pl1.paths)
        assertEquals(2, merged.favorites.global.size)
        assertEquals(5L, merged.plays["yt:dQw4w9WgXcQ"]?.count)
        assertEquals(7L, merged.dailyStats["2026-12-18"]?.plays)
        assertEquals(1260.0, merged.dailyStats["2026-12-18"]?.secs ?: 0.0, 0.01)
        assertEquals(2, merged.online.size)

        // Verify JSON wire round-trip
        val encoded = json.encodeToString(SyncSnapshot.serializer(), merged)
        val decoded = json.decodeFromString(SyncSnapshot.serializer(), encoded)
        assertEquals(merged.playlists.size, decoded.playlists.size)
        assertEquals(merged.dailyStats, decoded.dailyStats)
    }

    @Test
    fun youtubePlayerAndSearchParsersWorkOffline() {
        assertEquals("dQw4w9WgXcQ", YouTubeClient.extractVideoId("https://youtu.be/dQw4w9WgXcQ?t=42"))
        assertEquals("dQw4w9WgXcQ", YouTubeClient.extractVideoId("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL123456789012"))
        assertEquals("PL123456789012", YouTubeClient.extractPlaylistId("https://www.youtube.com/playlist?list=PL123456789012"))
        assertNull(YouTubeClient.extractVideoId("not a link"))

        val playerJson = json.parseToJsonElement(
            """
            {
              "playabilityStatus": { "status": "OK" },
              "videoDetails": { "title": "熱異常", "author": "25時、ナイトコードで。", "lengthSeconds": "241" },
              "streamingData": {
                "adaptiveFormats": [
                  { "mimeType": "video/mp4; codecs=\"avc1\"", "bitrate": 500000, "url": "https://example.com/v" },
                  { "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 140000, "url": "https://example.com/opus", "contentLength": "3200000" },
                  { "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 129000, "url": "https://example.com/m4a", "contentLength": "3100000" }
                ]
              }
            }
            """.trimIndent()
        ).jsonObject
        val parsed = YouTubeClient.parsePlayerResponse(playerJson, "dQw4w9WgXcQ")
        assertEquals("熱異常", parsed.title)
        assertEquals(241L, parsed.durationSecs)
        assertEquals(2, parsed.formats.size)
        val bestMp4 = YouTubeClient.pickBestFormat(parsed, preferMp4 = true)
        assertEquals("https://example.com/m4a", bestMp4.url)
        assertTrue(bestMp4.isMp4)
    }

    @Test
    fun trackModelHidesYoutubeAlbumAndPrefersLocalOfflineFile() {
        val online = Track(path = "yt:dQw4w9WgXcQ", title = "Test", artist = "Ado", album = "YouTube", durationSecs = 223)
        assertEquals("—", online.displayAlbum)
        assertTrue(online.isOnline)
        assertEquals("ytstream://video/dQw4w9WgXcQ", online.mediaUri)
        assertEquals("3:43", formatDuration(online.durationSecs))

        val hyphenId = Track(path = "yt:-1JrgE_fgR8", title = "Lavie", artist = "Angelycla")
        assertEquals("ytstream://video/-1JrgE_fgR8", hyphenId.mediaUri)
        assertEquals("-1JrgE_fgR8", YouTubeClient.extractVideoIdFromStreamUri(hyphenId.mediaUri))
        assertEquals("-1JrgE_fgR8", YouTubeClient.extractVideoIdFromStreamUri("ytstream://-1JrgE_fgR8"))

        val offline = online.copy(localFile = "/data/user/0/app/files/downloads/test.m4a")
        assertFalse(offline.isOnline)
        assertEquals("file:///data/user/0/app/files/downloads/test.m4a", offline.mediaUri)
    }

    @Test
    fun streamHelpersHandleIpv4OrderingHlsAndContentRange() {
        val v6 = InetAddress.getByName("2001:4860:4860::8888")
        val v4 = InetAddress.getByName("8.8.8.8")
        assertEquals(listOf(v4), YouTubeClient.orderPreferIpv4(listOf(v6, v4)))
        assertEquals(listOf(v6), YouTubeClient.orderPreferIpv4(listOf(v6)))

        assertEquals(2918866L, YouTubeDataSource.parseTotalFromContentRange("bytes 0-1572863/2918866"))
        assertNull(YouTubeDataSource.parseTotalFromContentRange("bytes 0-100/*"))

        val m3u = """
            #EXTM3U
            #EXT-X-MEDIA:URI="https://manifest.googlevideo.com/low/index.m3u8",TYPE=AUDIO,GROUP-ID="233"
            #EXT-X-MEDIA:URI="https://manifest.googlevideo.com/high/index.m3u8",TYPE=AUDIO,GROUP-ID="234"
        """.trimIndent()
        assertEquals("https://manifest.googlevideo.com/high/index.m3u8", YouTubeClient.extractBestHlsAudioPlaylist(m3u))
    }

    @Test
    fun spotifyImporterAndUniversalUrlClassifierMatchWindowsBehavior() {
        assertEquals("playlist" to "37i9dQZF1DXcBWIGoYBM5M", SpotifyImporter.parseSpotifyRef("https://open.spotify.com/intl-fr/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc"))
        assertEquals("album" to "4aawyAB9vmqN3uQ7FjRGTy", SpotifyImporter.parseSpotifyRef("spotify:album:4aawyAB9vmqN3uQ7FjRGTy"))
        assertEquals("track" to "4cOdK2wGLETKBW3PvgPWqT", SpotifyImporter.parseSpotifyRef("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"))
        assertNull(SpotifyImporter.parseSpotifyRef("https://youtube.com/watch?v=dQw4w9WgXcQ"))

        assertEquals(ImportUrlKind.SPOTIFY, classifyImportUrl("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"))
        assertEquals(ImportUrlKind.YOUTUBE_PLAYLIST, classifyImportUrl("https://music.youtube.com/playlist?list=PL123456789012"))
        assertEquals(ImportUrlKind.YOUTUBE_VIDEO, classifyImportUrl("https://youtube.com/shorts/dQw4w9WgXcQ"))
        assertEquals(ImportUrlKind.TEXT_LIST, classifyImportUrl("Ado - Show\nRADWIMPS - Sparkle"))

        val parsedText = SpotifyImporter.parseTextTrackList("1. Ado - Show\n2. RADWIMPS — Sparkle")
        assertEquals(2, parsedText.size)
        assertEquals("Ado", parsedText[0].artist)
        assertEquals("Show", parsedText[0].title)
        assertEquals("RADWIMPS", parsedText[1].artist)

        val ext = SpotifyExtTrack(title = "Sparkle", artist = "RADWIMPS", durationSecs = 182)
        val cover = Track(path = "yt:aaaaaaaaaaa", title = "Sparkle (Nightcore Cover)", artist = "Random", durationSecs = 150)
        val official = Track(path = "yt:bbbbbbbbbbb", title = "Sparkle (Official Audio)", artist = "RADWIMPS - Topic", durationSecs = 183)
        assertEquals(official.path, SpotifyImporter.pickBestYouTubeMatch(ext, listOf(cover, official))?.path)
    }

    @Test
    fun portableBackupV2AndPerPlaylistFavoritesRoundTrip() {
        val favs = FavoritesStore()
            .toggleGlobal("yt:dQw4w9WgXcQ")
            .toggleInPlaylist("pl-1", "yt:dQw4w9WgXcQ")
        assertTrue(favs.isFavorite("yt:dQw4w9WgXcQ"))
        assertTrue(favs.isFavoriteInPlaylist("pl-1", "yt:dQw4w9WgXcQ"))
        val replaced = favs.replacePath("yt:dQw4w9WgXcQ", "yt:-1JrgE_fgR8")
        assertTrue(replaced.isFavorite("yt:-1JrgE_fgR8"))
        assertTrue(replaced.isFavoriteInPlaylist("pl-1", "yt:-1JrgE_fgR8"))

        val backup = PortableBackup(
            version = 2,
            exportedAt = 123456789L,
            deviceId = "android-test",
            playlists = listOf(Playlist("pl-1", "Favorites Mix", listOf("yt:-1JrgE_fgR8"))),
            favorites = replaced,
            blocked = listOf("yt:badtrack123"),
        )
        val encoded = json.encodeToString(PortableBackup.serializer(), backup)
        val decoded = json.decodeFromString(PortableBackup.serializer(), encoded)
        assertEquals(2, decoded.version)
        assertEquals(1, decoded.playlists.size)
        assertEquals(listOf("yt:badtrack123"), decoded.blocked)
    }

    @Test
    fun unifiedReleaseVersionComparisonHandlesStableAndPreReleases() {
        assertTrue(YouTubeClient.isRemoteVersionNewer("v0.24.8", "0.24.7-android-test.3"))
        assertTrue(YouTubeClient.isRemoteVersionNewer("v0.24.8", "0.24.8-android-test"))
        assertFalse(YouTubeClient.isRemoteVersionNewer("v0.24.8", "0.24.8"))
        assertFalse(YouTubeClient.isRemoteVersionNewer("android-v0.24.7-test.3", "0.24.8"))
        assertTrue(YouTubeClient.isRemoteVersionNewer("android-v0.24.7-test.4", "0.24.7-android-test.3"))
    }

    @Test
    fun antiRateLimitGovernorCoalescesConcurrentHitsAndRecovers() {
        assertTrue(YouTubeClient.isBotCheckError("unplayable: Sign in to confirm you're not a bot"))
        assertTrue(YouTubeClient.isRateLimitError("YouTube player HTTP 429 Too Many Requests"))
        assertFalse(YouTubeClient.isRateLimitError("Private video"))

        val gov = YouTubeClient.AntiRateLimitGovernor(
            nominalGapMs = 320L,
            baseCooldownMs = 4_000L,
            maxCooldownMs = 45_000L,
            recoverAfter = 2,
        )
        val t0 = 100_000L
        val (w1, esc1) = gov.recordRateLimit(retryAfterSecs = null, nowMs = t0)
        assertTrue(esc1)
        assertTrue(w1 >= 4_000L)
        assertEquals(1, gov.currentStreak())

        // Concurrent hits during active cooldown coalesce without escalating streak.
        val (_, esc2) = gov.recordRateLimit(retryAfterSecs = null, nowMs = t0 + 400L)
        assertFalse(esc2)
        assertEquals(1, gov.currentStreak())

        // A fresh hit after cooldown escalates to streak 2.
        val (w3, esc3) = gov.recordRateLimit(retryAfterSecs = null, nowMs = t0 + w1 + 500L)
        assertTrue(esc3)
        assertTrue(w3 >= 8_000L)
        assertEquals(2, gov.currentStreak())

        // Clean completions recover streak smoothly.
        gov.recordSuccess()
        gov.recordSuccess()
        assertEquals(1, gov.currentStreak())
    }

    @Test
    fun googleDriveSyncHelpersEnforceMinimalScopeAndClassifyErrors() {
        assertEquals("MusicPlayer-Sync", GoogleDriveSyncClient.sanitizeFolderName(""))
        assertEquals("My-Music-Cloud", GoogleDriveSyncClient.sanitizeFolderName("My/Music\\Cloud"))
        assertEquals("O\\'Neill \\\\ Mix", GoogleDriveSyncClient.escapeDriveQuery("O'Neill \\ Mix"))

        val authUrl = GoogleDriveSyncClient.buildAuthUrl(
            clientId = "12345.apps.googleusercontent.com",
            redirectUri = "http://127.0.0.1:54321/callback",
            state = "st-9",
            codeChallenge = "challenge-xyz",
        )
        assertTrue(authUrl.contains("drive.file"))
        assertFalse(authUrl.contains("userinfo.email"))
        assertTrue(authUrl.contains("code_challenge_method=S256"))

        val parsed = GoogleDriveSyncClient.parseOAuthCallback("GET /callback?code=4%2F0AfJohX&state=st-9 HTTP/1.1")
        assertEquals("4/0AfJohX", parsed?.first)
        assertEquals("st-9", parsed?.second)
        assertNull(parsed?.third)

        val grantErr = GoogleDriveSyncClient.parseOAuthRefreshError(400, """{"error":"invalid_grant"}""")
        assertTrue(GoogleDriveSyncClient.isSessionExpiredError(grantErr))
        val disabledErr = GoogleDriveSyncClient.formatDriveApiError(
            403,
            """{"error":{"code":403,"message":"Google Drive API is disabled.","errors":[{"reason":"accessNotConfigured"}]}}""",
            "Lookup failed",
        )
        assertTrue(disabledErr.lowercase().contains("disabled"))
    }

    @Test
    fun smartDuplicateDetectorMatchesDifferentVideosAndAudioFingerprint() {
        fun mk(path: String, title: String, artist: String, dur: Long) = SmartTrackInput(
            path = path,
            title = title,
            artist = artist,
            durationSecs = dur,
            isOnline = path.startsWith("yt:"),
            fileBytes = 0L,
            ext = "yt",
            ytId = ytIdForPath(path),
            playlists = listOf("Mix"),
            playCount = 0L,
            isFavorite = false,
        )

        val tracks = listOf(
            mk("yt:aaaaaaaaaaa", "Ghost Train (Official MV)", "TRAP CHICK", 154L),
            mk("yt:bbbbbbbbbbb", "TRAP CHICK - Ghost Train [Lyrics] [HD]", "LyricsUploader", 156L),
            mk("yt:ccccccccccc", "Ghost Train (French Cover)", "FanSinger", 155L),
            mk("yt:ddddddddddd", "Ghost Train (Nightcore)", "NCChannel", 128L),
            mk("yt:11111111111", "熱異常 (Official Music Video)", "いよわ", 222L),
            mk("yt:22222222222", "いよわ - 熱異常 [Audio]", "いよわ - Topic", 220L),
            mk("yt:55555555555", "유령열차 (Ghost Train) / 하츠네 미쿠·카사네 테토", "TRAP CHICK 트랩칙", 153L),
        )
        val groups = SmartDuplicateDetector.findSmartDuplicates(tracks, includeAudioFp = false)
        assertEquals(2, groups.size)
        assertTrue(groups.any { it.items.size == 3 }) // All 3 Ghost Train videos (incl. bilingual Korean+English!) grouped; French Cover & Nightcore excluded!
        assertTrue(groups.any { it.items.size == 2 }) // Japanese 熱異常 pair

        // Verify perceptual spectral audio fingerprint matches time-shifted + volume-scaled same song
        val n = 16 * 8000
        val songA = FloatArray(n)
        val notesA = floatArrayOf(220f, 261.63f, 329.63f, 293.66f, 392f, 349.23f, 440f, 329.63f)
        for (i in 0 until n) {
            val t = i / 8000.0
            val base = notesA[((t * 2.5).toInt()) % notesA.size]
            val mf = base * (1.0 + 0.005 * kotlin.math.sin(t * 11.0))
            songA[i] = (
                0.45 * kotlin.math.sin(2.0 * Math.PI * mf * t) +
                    0.25 * kotlin.math.sin(2.0 * Math.PI * mf * 2.0 * t) +
                    0.15 * kotlin.math.sin(2.0 * Math.PI * mf * 3.0 * t) +
                    0.10 * kotlin.math.cos(2.0 * Math.PI * (base * 1.5) * t)
                ).toFloat()
        }
        val shift = (2.5 * 8000).toInt()
        val songB = FloatArray(n)
        for (i in shift until n) songB[i] = songA[i - shift] * 0.45f

        val songC = FloatArray(n)
        val notesC = floatArrayOf(523.25f, 196f, 659.25f, 164.81f, 587.33f, 246.94f, 493.88f)
        for (i in 0 until n) {
            val t = i / 8000.0
            val base = notesC[((t * 4.0).toInt()) % notesC.size]
            songC[i] = (
                0.5 * kotlin.math.sin(2.0 * Math.PI * base * t) +
                    0.3 * kotlin.math.sin(2.0 * Math.PI * (base * 2.5) * t)
                ).toFloat()
        }

        val fpA = SmartDuplicateDetector.computePcmFingerprint(songA)
        val fpB = SmartDuplicateDetector.computePcmFingerprint(songB)
        val fpC = SmartDuplicateDetector.computePcmFingerprint(songC)
        val simSame = SmartDuplicateDetector.compareFingerprints(fpA, fpB)
        val simDiff = SmartDuplicateDetector.compareFingerprints(fpA, fpC)
        assertTrue("Expected time-shifted same audio >= 0.85, got $simSame", simSame >= 0.85f)
        assertTrue("Expected different audio < 0.72, got $simDiff", simDiff < 0.72f)
    }

    @Test
    fun smartDedupRejectsSameArtistDifferentSongsAndFindsPlaylistDuplicate() {
        val artist = "MAISONdes -メゾン・デ- / 日曜日のメゾンデ"
        fun mk(path: String, title: String, art: String, dur: Long, online: Boolean) =
            SmartTrackInput(
                path = path,
                localFilePath = if (online) "" else path,
                title = title,
                artist = art,
                durationSecs = dur,
                isOnline = online,
                fileBytes = if (online) 0L else 4_000_000L,
                ext = if (online) "yt" else "mp3",
                ytId = ytIdForPath(path),
                playlists = listOf("Favorite Songs"),
                playCount = 1L,
                isFavorite = false,
            )

        val tracks = listOf(
            mk("/music/A lonely night [Pr5nzMprHDM].mp3", "A lonely night - Lonely Get Wild -", "MAISONdes, Ainy, RED", 239, false),
            mk("/music/Thunder blossom [xE81dPkDYOQ].mp3", "Thunder blossom", "MAISONdes, 9Lana, SAKURAmoti", 218, false),
            mk("/music/I like you [aaaaaaaaaaa].mp3", "I like you", "MAISONdes, Aimer, wanuka", 208, false),
            mk("/music/Love Trap Muchu [bbbbbbbbbbb].mp3", "Love Trap Muchu", "MAISONdes, asmi, THREEE", 205, false),
            mk("yt:pQpqLtj6-t0", "You make me feel spring", artist, 212, true),
            mk("yt:cccccccccc1", "Thunder blossom", artist, 218, true),
        )
        var lastPhase = ""
        val groups = SmartDuplicateDetector.findSmartDuplicates(
            tracks = tracks,
            includeAudioFp = false,
            cacheFile = null,
            onProgress = { phase, _, _ -> lastPhase = phase },
        )
        assertEquals("Done", lastPhase)
        // Only the 1 true duplicate ("Thunder blossom") must group — NEVER other MAISONdes songs!
        assertEquals(1, groups.size)
        assertEquals(2, groups[0].items.size)

        // Single-track playlist duplicate check
        val dupHit = SmartDuplicateDetector.findPlaylistDuplicate(
            mk("yt:dddddddddd2", "Thunder blossom (Official MV)", artist, 219, true),
            tracks.take(4),
        )
        assertTrue(dupHit != null)
        val nonDup = SmartDuplicateDetector.findPlaylistDuplicate(
            mk("yt:pQpqLtj6-t0", "You make me feel spring", artist, 212, true),
            tracks.take(4),
        )
        assertTrue(nonDup == null)
    }
}
