package com.oniolivvs.musicplayer.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.oniolivvs.musicplayer.model.AppSettings
import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.FollowEntry
import com.oniolivvs.musicplayer.model.GoogleDriveTokens
import com.oniolivvs.musicplayer.model.HistoryEntry
import com.oniolivvs.musicplayer.model.LocalSnapshotInfo
import com.oniolivvs.musicplayer.model.LocalSyncMeta
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.PlaybackSaved
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.PortableBackup
import com.oniolivvs.musicplayer.model.StoreFileHealth
import com.oniolivvs.musicplayer.model.Track
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import java.io.File
import java.security.KeyStore
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Crash-safe atomic JSON store (`*.tmp` + `.bak` fallback) mirroring Windows `store.rs`,
 * paired with Android Keystore AES-256-GCM encrypted storage for GitHub & Spotify secrets,
 * Portable Backup v2 export/import (Windows ↔ Android compatible), and 5 rolling local snapshots.
 */
class MusicStore(private val context: Context) {
    companion object {
        private const val MAX_LOCAL_SNAPSHOTS = 5
    }

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        prettyPrint = false
        isLenient = true
    }

    private val prettyJson = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        prettyPrint = true
        isLenient = true
    }

    private val storeDir: File
        get() = File(context.filesDir, "store").apply { if (!exists()) mkdirs() }

    private val snapshotDir: File
        get() = File(context.filesDir, "snapshots").apply { if (!exists()) mkdirs() }

    private fun <T> readAtomic(name: String, serializer: KSerializer<T>, defaultValue: () -> T): T {
        val primary = File(storeDir, "$name.json")
        val backup = File(storeDir, "$name.json.bak")
        for (candidate in listOf(primary, backup)) {
            if (!candidate.exists()) continue
            val parsed = runCatching {
                val raw = candidate.readText().removePrefix("\uFEFF").trim()
                if (raw.isEmpty()) null else json.decodeFromString(serializer, raw)
            }.getOrNull()
            if (parsed != null) return parsed
        }
        return defaultValue()
    }

    private fun <T> writeAtomic(name: String, serializer: KSerializer<T>, value: T) {
        synchronized(this) {
            val primary = File(storeDir, "$name.json")
            val backup = File(storeDir, "$name.json.bak")
            val tmp = File(storeDir, "$name.json.tmp")
            val encoded = json.encodeToString(serializer, value)
            tmp.writeText(encoded)
            if (primary.exists()) {
                runCatching { primary.copyTo(backup, overwrite = true) }
            }
            if (!tmp.renameTo(primary)) {
                tmp.copyTo(primary, overwrite = true)
                tmp.delete()
            }
        }
    }

    fun loadSettings(): AppSettings {
        val s = readAtomic("settings", AppSettings.serializer()) { AppSettings() }
        return if (s.deviceId.isBlank()) {
            val fixed = s.copy(deviceId = "android-" + UUID.randomUUID().toString().replace("-", "").take(12))
            saveSettings(fixed)
            fixed
        } else {
            s
        }
    }

    fun saveSettings(settings: AppSettings) = writeAtomic("settings", AppSettings.serializer(), settings)

    fun loadPlaylists(): List<Playlist> =
        readAtomic("playlists", ListSerializer(Playlist.serializer())) { emptyList() }

    fun savePlaylists(playlists: List<Playlist>) =
        writeAtomic("playlists", ListSerializer(Playlist.serializer()), playlists)

    fun loadOnlineTracks(): Map<String, Track> =
        readAtomic("online", MapSerializer(String.serializer(), Track.serializer())) { emptyMap() }

    fun saveOnlineTracks(tracks: Map<String, Track>) =
        writeAtomic("online", MapSerializer(String.serializer(), Track.serializer()), tracks)

    fun loadFavorites(): FavoritesStore =
        readAtomic("favorites", FavoritesStore.serializer()) { FavoritesStore() }

    fun saveFavorites(favorites: FavoritesStore) =
        writeAtomic("favorites", FavoritesStore.serializer(), favorites)

    fun loadPlays(): Map<String, PlayStat> =
        readAtomic("plays", MapSerializer(String.serializer(), PlayStat.serializer())) { emptyMap() }

    fun savePlays(plays: Map<String, PlayStat>) =
        writeAtomic("plays", MapSerializer(String.serializer(), PlayStat.serializer()), plays)

    fun loadDailyStats(): Map<String, DailyListeningStat> =
        readAtomic("daily_stats", MapSerializer(String.serializer(), DailyListeningStat.serializer())) { emptyMap() }

    fun saveDailyStats(stats: Map<String, DailyListeningStat>) =
        writeAtomic("daily_stats", MapSerializer(String.serializer(), DailyListeningStat.serializer()), stats)

    fun loadHistory(): List<HistoryEntry> =
        readAtomic("history", ListSerializer(HistoryEntry.serializer())) { emptyList() }

    fun saveHistory(history: List<HistoryEntry>) =
        writeAtomic("history", ListSerializer(HistoryEntry.serializer()), history.take(200))

    fun loadFollows(): List<FollowEntry> =
        readAtomic("follows", ListSerializer(FollowEntry.serializer())) { emptyList() }

    fun saveFollows(follows: List<FollowEntry>) =
        writeAtomic("follows", ListSerializer(FollowEntry.serializer()), follows)

    fun loadBlocked(): List<String> =
        readAtomic("blocked", ListSerializer(String.serializer())) { emptyList() }

    fun saveBlocked(blocked: List<String>) =
        writeAtomic("blocked", ListSerializer(String.serializer()), blocked.distinct())

    fun loadPlaybackSaved(): PlaybackSaved =
        readAtomic("playback", PlaybackSaved.serializer()) { PlaybackSaved() }

    fun savePlaybackSaved(saved: PlaybackSaved) =
        writeAtomic("playback", PlaybackSaved.serializer(), saved)

    fun loadSyncMeta(): LocalSyncMeta =
        readAtomic("sync_meta", LocalSyncMeta.serializer()) { LocalSyncMeta() }

    fun saveSyncMeta(meta: LocalSyncMeta) =
        writeAtomic("sync_meta", LocalSyncMeta.serializer(), meta)

    fun loadSearchHistory(): List<String> =
        readAtomic("search_history", ListSerializer(String.serializer())) { emptyList() }

    fun saveSearchHistory(items: List<String>) =
        writeAtomic("search_history", ListSerializer(String.serializer()), items.take(15))

    // ─── Portable Backup v2 (Windows ↔ Android compatible) & 5 Local Snapshots ───

    fun portableSettingsMap(s: AppSettings): Map<String, JsonElement> = mapOf(
        "theme" to JsonPrimitive(s.theme),
        "accent" to JsonPrimitive(s.accent),
        "fontFamily" to JsonPrimitive(s.fontFamily),
        "artworkTheme" to JsonPrimitive(s.artworkTheme),
        "bgBlur" to JsonPrimitive(s.bgBlur),
        "bgDim" to JsonPrimitive(s.bgDim),
        "compactRows" to JsonPrimitive(s.compactRows),
        "recoEnabled" to JsonPrimitive(s.recoEnabled),
        "normalizeDefault" to JsonPrimitive(s.normalizeDefault),
        "resumePlayback" to JsonPrimitive(s.resumePlayback),
        "continueWithLibrary" to JsonPrimitive(s.continueWithLibrary),
        "shuffleDefault" to JsonPrimitive(s.shuffleDefault),
        "repeatDefault" to JsonPrimitive(s.repeatDefault),
        "downloadQuality" to JsonPrimitive(s.downloadQuality),
        "autoSaveImports" to JsonPrimitive(s.autoSaveImports),
        "autoFollowImports" to JsonPrimitive(s.autoFollowImports),
        "autoDownloadFollows" to JsonPrimitive(s.autoDownloadFollows),
        "autoLyrics" to JsonPrimitive(s.autoLyrics),
        "lyricsSaveLocal" to JsonPrimitive(s.lyricsSaveLocal),
        "lyricsLrclib" to JsonPrimitive(s.lyricsLrclib),
        "lyricsYoutubeCaptions" to JsonPrimitive(s.lyricsYoutubeCaptions),
        "lyricsLanguage" to JsonPrimitive(s.lyricsLanguage),
        "showBlocked" to JsonPrimitive(s.showBlocked),
        "ytView" to JsonPrimitive(s.ytView),
        "playbackSpeed" to JsonPrimitive(s.playbackSpeed),
    )

    fun applyPortableSettings(
        current: AppSettings,
        map: Map<String, JsonElement>,
        remoteUpdatedAt: Long = System.currentTimeMillis(),
    ): AppSettings {
        fun str(k: String, def: String) = (map[k] as? JsonPrimitive)?.content?.takeIf { it.isNotBlank() } ?: def
        fun bool(k: String, def: Boolean) = (map[k] as? JsonPrimitive)?.content?.toBooleanStrictOrNull() ?: def
        fun intVal(k: String, def: Int) = (map[k] as? JsonPrimitive)?.content?.toIntOrNull() ?: def
        fun floatVal(k: String, def: Float) = (map[k] as? JsonPrimitive)?.content?.toFloatOrNull() ?: def
        return current.copy(
            theme = str("theme", current.theme),
            accent = str("accent", current.accent),
            fontFamily = str("fontFamily", current.fontFamily),
            artworkTheme = bool("artworkTheme", current.artworkTheme),
            bgBlur = intVal("bgBlur", current.bgBlur).coerceIn(0, 40),
            bgDim = intVal("bgDim", current.bgDim).coerceIn(0, 90),
            compactRows = bool("compactRows", current.compactRows),
            recoEnabled = bool("recoEnabled", current.recoEnabled),
            normalizeDefault = bool("normalizeDefault", current.normalizeDefault),
            resumePlayback = bool("resumePlayback", current.resumePlayback),
            continueWithLibrary = bool("continueWithLibrary", current.continueWithLibrary),
            shuffleDefault = bool("shuffleDefault", current.shuffleDefault),
            repeatDefault = str("repeatDefault", current.repeatDefault),
            playbackSpeed = floatVal("playbackSpeed", current.playbackSpeed).coerceIn(0.5f, 2.0f),
            downloadQuality = str("downloadQuality", current.downloadQuality),
            autoSaveImports = bool("autoSaveImports", current.autoSaveImports),
            autoFollowImports = bool("autoFollowImports", current.autoFollowImports),
            autoDownloadFollows = bool("autoDownloadFollows", current.autoDownloadFollows),
            autoLyrics = bool("autoLyrics", current.autoLyrics),
            lyricsSaveLocal = bool("lyricsSaveLocal", current.lyricsSaveLocal),
            lyricsLrclib = bool("lyricsLrclib", current.lyricsLrclib),
            lyricsYoutubeCaptions = bool("lyricsYoutubeCaptions", current.lyricsYoutubeCaptions),
            lyricsLanguage = str("lyricsLanguage", current.lyricsLanguage),
            showBlocked = bool("showBlocked", current.showBlocked),
            ytView = str("ytView", current.ytView),
            settingsUpdatedAt = remoteUpdatedAt.coerceAtLeast(current.settingsUpdatedAt),
        )
    }

    fun buildBackupJson(
        settings: AppSettings,
        playlists: List<Playlist>,
        favorites: FavoritesStore,
        follows: List<FollowEntry>,
        plays: Map<String, PlayStat>,
        dailyStats: Map<String, DailyListeningStat>,
        history: List<HistoryEntry>,
        blocked: List<String>,
        online: Map<String, Track>,
    ): String {
        val bundle = PortableBackup(
            version = 2,
            exportedAt = System.currentTimeMillis(),
            deviceId = settings.deviceId,
            settings = portableSettingsMap(settings),
            playlists = playlists,
            favorites = favorites,
            follows = follows,
            plays = plays,
            dailyStats = dailyStats,
            history = history,
            blocked = blocked,
            online = online,
        )
        return prettyJson.encodeToString(PortableBackup.serializer(), bundle)
    }

    fun parseBackupJson(raw: String): Result<PortableBackup> = runCatching {
        val clean = raw.removePrefix("\uFEFF").trim()
        json.decodeFromString(PortableBackup.serializer(), clean)
    }

    fun createLocalSnapshot(backupJson: String): LocalSnapshotInfo {
        val stamp = SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.US).format(Date())
        val file = File(snapshotDir, "snapshot-$stamp.json")
        file.writeText(backupJson)
        // Prune to keep the newest 5 snapshots
        val all = snapshotDir.listFiles { f -> f.isFile && f.name.endsWith(".json") }
            ?.sortedByDescending { it.lastModified() }
            .orEmpty()
        all.drop(MAX_LOCAL_SNAPSHOTS).forEach { runCatching { it.delete() } }
        return LocalSnapshotInfo(file.name, file.absolutePath, file.length(), file.lastModified())
    }

    fun listLocalSnapshots(): List<LocalSnapshotInfo> =
        snapshotDir.listFiles { f -> f.isFile && f.name.endsWith(".json") }
            ?.sortedByDescending { it.lastModified() }
            ?.map { LocalSnapshotInfo(it.name, it.absolutePath, it.length(), it.lastModified()) }
            .orEmpty()

    fun readLocalSnapshot(path: String): Result<PortableBackup> = runCatching {
        val file = File(path)
        require(file.exists() && file.parentFile?.canonicalPath == snapshotDir.canonicalPath) {
            "Snapshot not found"
        }
        parseBackupJson(file.readText()).getOrThrow()
    }

    fun inspectStoreHealth(): List<StoreFileHealth> =
        storeDir.listFiles { f -> f.isFile && f.name.endsWith(".json") }
            ?.sortedBy { it.name }
            ?.map { f ->
                StoreFileHealth(
                    name = f.name,
                    bytes = f.length(),
                    hasBackup = File(storeDir, "${f.name}.bak").exists(),
                )
            }
            .orEmpty()

    // ─── Encrypted Secrets Storage via Android Keystore (AES-256-GCM) ─────────

    private val prefs by lazy {
        context.getSharedPreferences("mp_secure_vault", Context.MODE_PRIVATE)
    }

    private fun getOrCreateSecretKey(): SecretKey {
        val alias = "mp_github_sync_aes_key"
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        val keyGen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        keyGen.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return keyGen.generateKey()
    }

    private fun saveEncryptedSecret(prefix: String, value: String) {
        val clean = value.trim()
        require(clean.isNotEmpty() && clean.none { it.isWhitespace() || it.isISOControl() }) {
            "Invalid secret value"
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateSecretKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(clean.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString("${prefix}_iv", Base64.encodeToString(iv, Base64.NO_WRAP))
            .putString("${prefix}_ct", Base64.encodeToString(ciphertext, Base64.NO_WRAP))
            .apply()
    }

    private fun loadEncryptedSecret(prefix: String): String? = runCatching {
        val ivStr = prefs.getString("${prefix}_iv", null) ?: return null
        val ctStr = prefs.getString("${prefix}_ct", null) ?: return null
        val iv = Base64.decode(ivStr, Base64.NO_WRAP)
        val ct = Base64.decode(ctStr, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateSecretKey(), GCMParameterSpec(128, iv))
        String(cipher.doFinal(ct), Charsets.UTF_8)
    }.getOrNull()

    private fun clearEncryptedSecret(prefix: String) {
        prefs.edit().remove("${prefix}_iv").remove("${prefix}_ct").apply()
    }

    private fun saveEncryptedText(prefix: String, value: String) {
        val clean = value.trim()
        require(clean.isNotEmpty()) { "Empty encrypted payload" }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateSecretKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(clean.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString("${prefix}_iv", Base64.encodeToString(iv, Base64.NO_WRAP))
            .putString("${prefix}_ct", Base64.encodeToString(ciphertext, Base64.NO_WRAP))
            .apply()
    }

    fun hasGithubToken(): Boolean = !loadGithubToken().isNullOrBlank()
    fun saveGithubToken(token: String) = saveEncryptedSecret("gh", token)
    fun loadGithubToken(): String? = loadEncryptedSecret("gh")
    fun clearGithubToken() = clearEncryptedSecret("gh")

    fun hasGdriveTokens(): Boolean = loadGdriveTokens() != null
    fun saveGdriveTokens(tokens: GoogleDriveTokens) {
        val raw = json.encodeToString(GoogleDriveTokens.serializer(), tokens)
        saveEncryptedText("gd_tok", raw)
    }
    fun loadGdriveTokens(): GoogleDriveTokens? {
        val raw = loadEncryptedSecret("gd_tok") ?: return null
        return runCatching { json.decodeFromString(GoogleDriveTokens.serializer(), raw) }
            .getOrNull()
            ?.takeIf { it.accessToken.isNotBlank() || it.refreshToken.isNotBlank() }
    }
    fun clearGdriveTokens() = clearEncryptedSecret("gd_tok")

    fun hasGdriveClientSecret(): Boolean = !loadGdriveClientSecret().isNullOrBlank()
    fun saveGdriveClientSecret(secret: String) {
        val clean = secret.trim()
        if (clean.isEmpty()) clearGdriveClientSecret() else saveEncryptedSecret("gd_sec", clean)
    }
    fun loadGdriveClientSecret(): String? = loadEncryptedSecret("gd_sec")
    fun clearGdriveClientSecret() = clearEncryptedSecret("gd_sec")

    fun hasSpotifyCredentials(): Boolean =
        !loadSpotifyClientId().isNullOrBlank() && !loadSpotifyClientSecret().isNullOrBlank()

    fun saveSpotifyCredentials(clientId: String, clientSecret: String) {
        saveEncryptedSecret("sp_id", clientId)
        saveEncryptedSecret("sp_sec", clientSecret)
    }

    fun loadSpotifyClientId(): String? = loadEncryptedSecret("sp_id")
    fun loadSpotifyClientSecret(): String? = loadEncryptedSecret("sp_sec")
    fun clearSpotifyCredentials() {
        clearEncryptedSecret("sp_id")
        clearEncryptedSecret("sp_sec")
    }
}
