package com.oniolivvs.musicplayer.data

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.oniolivvs.musicplayer.model.AppSettings
import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.FollowEntry
import com.oniolivvs.musicplayer.model.HistoryEntry
import com.oniolivvs.musicplayer.model.LocalSyncMeta
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.Track
import kotlinx.serialization.KSerializer
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Crash-safe atomic JSON store (`*.tmp` + `.bak` fallback) mirroring Windows `store.rs`,
 * paired with Android Keystore AES-GCM encrypted storage for the GitHub Gist PAT.
 */
class MusicStore(private val context: Context) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        prettyPrint = false
        isLenient = true
    }

    private val storeDir: File
        get() = File(context.filesDir, "store").apply { if (!exists()) mkdirs() }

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

    fun loadSyncMeta(): LocalSyncMeta =
        readAtomic("sync_meta", LocalSyncMeta.serializer()) { LocalSyncMeta() }

    fun saveSyncMeta(meta: LocalSyncMeta) =
        writeAtomic("sync_meta", LocalSyncMeta.serializer(), meta)

    fun loadSearchHistory(): List<String> =
        readAtomic("search_history", ListSerializer(String.serializer())) { emptyList() }

    fun saveSearchHistory(items: List<String>) =
        writeAtomic("search_history", ListSerializer(String.serializer()), items.take(15))

    // ─── Encrypted GitHub PAT storage via Android Keystore (AES-256-GCM) ──────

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

    fun hasGithubToken(): Boolean = !loadGithubToken().isNullOrBlank()

    fun saveGithubToken(token: String) {
        val clean = token.trim()
        require(clean.isNotEmpty() && clean.none { it.isWhitespace() || it.isISOControl() }) {
            "Invalid GitHub token"
        }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateSecretKey())
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(clean.toByteArray(Charsets.UTF_8))
        prefs.edit()
            .putString("gh_iv", Base64.encodeToString(iv, Base64.NO_WRAP))
            .putString("gh_ct", Base64.encodeToString(ciphertext, Base64.NO_WRAP))
            .apply()
    }

    fun loadGithubToken(): String? = runCatching {
        val ivStr = prefs.getString("gh_iv", null) ?: return null
        val ctStr = prefs.getString("gh_ct", null) ?: return null
        val iv = Base64.decode(ivStr, Base64.NO_WRAP)
        val ct = Base64.decode(ctStr, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateSecretKey(), GCMParameterSpec(128, iv))
        String(cipher.doFinal(ct), Charsets.UTF_8)
    }.getOrNull()

    fun clearGithubToken() {
        prefs.edit().remove("gh_iv").remove("gh_ct").apply()
    }
}
