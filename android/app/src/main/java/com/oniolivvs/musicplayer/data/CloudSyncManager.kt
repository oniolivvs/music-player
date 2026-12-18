package com.oniolivvs.musicplayer.data

import com.oniolivvs.musicplayer.model.DailyListeningStat
import com.oniolivvs.musicplayer.model.FavoritesStore
import com.oniolivvs.musicplayer.model.HistoryEntry
import com.oniolivvs.musicplayer.model.LocalSyncMeta
import com.oniolivvs.musicplayer.model.PlayStat
import com.oniolivvs.musicplayer.model.Playlist
import com.oniolivvs.musicplayer.model.SyncSnapshot
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.normKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import kotlin.math.max

/**
 * Conflict-free GitHub Gist synchronization compatible 1:1 with Music Player Windows
 * (`music-player-sync.json`, schema v1): merges playlists, online tracks, favorites,
 * play counts, and per-device CRDT G-Counter daily listening stats seamlessly.
 */
class CloudSyncManager(private val http: OkHttpClient) {

    companion object {
        const val SYNC_FILENAME = "music-player-sync.json"
        private const val GITHUB_API = "https://api.github.com"
        private val JSON_MEDIA = "application/json; charset=utf-8".toMediaType()

        private val json = Json {
            ignoreUnknownKeys = true
            encodeDefaults = true
            isLenient = true
        }

        fun absorbLocalDaily(
            meta: LocalSyncMeta,
            deviceId: String,
            localDaily: Map<String, DailyListeningStat>,
        ): LocalSyncMeta {
            val nextDeviceDaily = meta.deviceDaily.mapValues { it.value.toMutableMap() }.toMutableMap()
            val bucket = nextDeviceDaily.getOrPut(deviceId) { mutableMapOf() }
            for ((day, cur) in localDaily) {
                val prev = meta.lastDailyTotals[day] ?: DailyListeningStat()
                val dp = (cur.plays - prev.plays).coerceAtLeast(0L)
                val ds = (cur.secs - prev.secs).coerceAtLeast(0.0)
                if (dp > 0L || ds > 0.01) {
                    val existing = bucket[day] ?: DailyListeningStat()
                    bucket[day] = DailyListeningStat(
                        plays = existing.plays + dp,
                        secs = existing.secs + ds,
                    )
                } else if (!bucket.containsKey(day) && (cur.plays > 0L || cur.secs > 0.0) &&
                    prev.plays == 0L && prev.secs == 0.0
                ) {
                    bucket[day] = cur
                }
            }
            return meta.copy(
                deviceId = deviceId,
                deviceDaily = nextDeviceDaily.mapValues { it.value.toMap() },
                lastDailyTotals = localDaily,
            )
        }

        /** Pure conflict-free merge of local + remote `SyncSnapshot` — unit-tested offline. */
        fun mergeSnapshots(local: SyncSnapshot, remote: SyncSnapshot): SyncSnapshot {
            val resetAt = max(local.statsResetAt, remote.statsResetAt)

            // 1. Playlists: merge by ID, union track lists preserving order
            val plById = LinkedHashMap<String, Playlist>()
            for (pl in local.playlists) plById[pl.id] = pl
            for (rpl in remote.playlists) {
                val existing = plById[rpl.id]
                if (existing == null) {
                    plById[rpl.id] = rpl
                } else {
                    val seen = existing.paths.map { normKey(it) }.toMutableSet()
                    val mergedPaths = existing.paths.toMutableList()
                    for (p in rpl.paths) {
                        if (seen.add(normKey(p))) mergedPaths.add(p)
                    }
                    plById[rpl.id] = existing.copy(
                        name = existing.name.ifBlank { rpl.name },
                        paths = mergedPaths,
                        sourceUrl = existing.sourceUrl ?: rpl.sourceUrl,
                    )
                }
            }

            // 2. Online tracks metadata: union by key
            val online = LinkedHashMap<String, Track>()
            online.putAll(remote.online)
            for ((k, v) in local.online) {
                val prev = online[k]
                online[k] = if (prev == null) v else v.copy(
                    title = v.title.ifBlank { prev.title },
                    artist = v.artist.ifBlank { prev.artist },
                    album = v.album.ifBlank { prev.album },
                    thumbnail = v.thumbnail.ifBlank { prev.thumbnail },
                    durationSecs = if (v.durationSecs > 0) v.durationSecs else prev.durationSecs,
                )
            }

            // 3. Favorites: union global + per-playlist
            val favSeen = LinkedHashSet<String>()
            val favGlobal = mutableListOf<String>()
            for (p in local.favorites.global + remote.favorites.global) {
                if (favSeen.add(normKey(p))) favGlobal.add(p)
            }
            val favByPl = LinkedHashMap<String, List<String>>()
            val allPlIds = (local.favorites.byPlaylist.keys + remote.favorites.byPlaylist.keys)
            for (pid in allPlIds) {
                val seen = LinkedHashSet<String>()
                val merged = mutableListOf<String>()
                for (p in (local.favorites.byPlaylist[pid].orEmpty() + remote.favorites.byPlaylist[pid].orEmpty())) {
                    if (seen.add(normKey(p))) merged.add(p)
                }
                favByPl[pid] = merged
            }

            // 4. Plays & Daily CRDT G-Counter merge (respecting explicit statsResetAt)
            val mergedPlays = LinkedHashMap<String, PlayStat>()
            val useLocalStats = local.updatedAt >= resetAt || local.statsResetAt >= resetAt
            val useRemoteStats = remote.updatedAt >= resetAt || remote.statsResetAt >= resetAt
            if (useLocalStats) mergedPlays.putAll(local.plays)
            if (useRemoteStats) {
                for ((k, rv) in remote.plays) {
                    val lv = mergedPlays[k]
                    mergedPlays[k] = if (lv == null) rv else PlayStat(
                        count = max(lv.count, rv.count),
                        secs = max(lv.secs, rv.secs),
                        last = max(lv.last, rv.last),
                    )
                }
            }

            val mergedDeviceDaily = LinkedHashMap<String, MutableMap<String, DailyListeningStat>>()
            fun absorbDevMap(src: Map<String, Map<String, DailyListeningStat>>) {
                for ((dev, days) in src) {
                    val dst = mergedDeviceDaily.getOrPut(dev) { LinkedHashMap() }
                    for ((day, stat) in days) {
                        val prev = dst[day]
                        dst[day] = if (prev == null) stat else DailyListeningStat(
                            plays = max(prev.plays, stat.plays),
                            secs = max(prev.secs, stat.secs),
                        )
                    }
                }
            }
            if (useLocalStats) absorbDevMap(local.deviceDaily)
            if (useRemoteStats) absorbDevMap(remote.deviceDaily)

            val mergedDaily = LinkedHashMap<String, DailyListeningStat>()
            for ((_, days) in mergedDeviceDaily) {
                for ((day, stat) in days) {
                    val cur = mergedDaily[day] ?: DailyListeningStat()
                    mergedDaily[day] = DailyListeningStat(
                        plays = cur.plays + stat.plays,
                        secs = cur.secs + stat.secs,
                    )
                }
            }
            // Fallback max with flat dailyStats for legacy snapshots without deviceDaily
            for (flat in listOfNotNull(
                local.dailyStats.takeIf { useLocalStats },
                remote.dailyStats.takeIf { useRemoteStats },
            )) {
                for ((day, stat) in flat) {
                    val cur = mergedDaily[day]
                    mergedDaily[day] = if (cur == null) stat else DailyListeningStat(
                        plays = max(cur.plays, stat.plays),
                        secs = max(cur.secs, stat.secs),
                    )
                }
            }

            // 5. History: union deduplicated by (path, at), newest first, capped at 200
            val hist = (local.history + remote.history)
                .distinctBy { "${normKey(it.path)}@${it.at}" }
                .sortedByDescending { it.at }
                .take(200)

            val blocked = (local.blocked + remote.blocked).distinctBy { normKey(it) }

            return SyncSnapshot(
                version = 1,
                updatedAt = System.currentTimeMillis(),
                deviceId = local.deviceId,
                settingsUpdatedAt = max(local.settingsUpdatedAt, remote.settingsUpdatedAt),
                settings = if (remote.settingsUpdatedAt > local.settingsUpdatedAt && remote.settings.isNotEmpty()) {
                    remote.settings
                } else {
                    local.settings
                },
                playlists = plById.values.toList(),
                favorites = FavoritesStore(global = favGlobal, byPlaylist = favByPl),
                follows = (local.follows + remote.follows).distinctBy { it.id.ifBlank { it.url } },
                plays = mergedPlays,
                dailyStats = mergedDaily,
                deviceDaily = mergedDeviceDaily.mapValues { it.value.toMap() },
                statsResetAt = resetAt,
                history = hist,
                blocked = blocked,
                online = online,
            )
        }
    }

    data class SyncOutcome(
        val gistId: String,
        val merged: SyncSnapshot,
        val summary: String,
    )

    suspend fun syncWithGithubGist(
        token: String,
        existingGistId: String,
        localSnapshot: SyncSnapshot,
    ): Result<SyncOutcome> = withContext(Dispatchers.IO) {
        runCatching {
            val cleanToken = token.trim()
            if (cleanToken.isEmpty()) throw IOException("No GitHub token configured")

            // 1. Locate existing gist (by configured ID or auto-discover by SYNC_FILENAME)
            var gistId = existingGistId.trim()
            var remoteSnapshot: SyncSnapshot? = null

            if (gistId.isNotEmpty()) {
                remoteSnapshot = fetchGistSnapshot(cleanToken, gistId)
                if (remoteSnapshot == null) gistId = ""
            }
            if (gistId.isEmpty()) {
                val discovered = discoverSyncGistId(cleanToken)
                if (discovered != null) {
                    gistId = discovered
                    remoteSnapshot = fetchGistSnapshot(cleanToken, gistId)
                }
            }

            // 2. Merge conflict-free
            val merged = if (remoteSnapshot != null) {
                mergeSnapshots(localSnapshot, remoteSnapshot)
            } else {
                localSnapshot.copy(updatedAt = System.currentTimeMillis())
            }

            // 3. Push merged snapshot back to private GitHub Gist
            val serialized = json.encodeToString(SyncSnapshot.serializer(), merged)
            val finalGistId = if (gistId.isNotEmpty()) {
                patchGist(cleanToken, gistId, serialized)
                gistId
            } else {
                createGist(cleanToken, serialized)
            }

            val summary = "Synced ${merged.playlists.size} playlists · ${merged.online.size} online tracks · ${merged.favorites.global.size} favorites"
            SyncOutcome(gistId = finalGistId, merged = merged, summary = summary)
        }
    }

    private fun ghReq(url: String, token: String): Request.Builder =
        Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "MusicPlayerAndroid/0.24.8")

    private fun discoverSyncGistId(token: String): String? {
        val req = ghReq("$GITHUB_API/gists?per_page=30", token).get().build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw IOException("GitHub API HTTP ${resp.code}")
            val arr = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonArray
            for (el in arr) {
                val obj = el.jsonObject
                val files = obj["files"]?.jsonObject ?: continue
                if (files.containsKey(SYNC_FILENAME)) {
                    return obj["id"]?.jsonPrimitive?.contentOrNull
                }
            }
            return null
        }
    }

    private fun fetchGistSnapshot(token: String, gistId: String): SyncSnapshot? {
        val req = ghReq("$GITHUB_API/gists/$gistId", token).get().build()
        http.newCall(req).execute().use { resp ->
            if (resp.code == 404) return null
            if (!resp.isSuccessful) throw IOException("GitHub Gist fetch HTTP ${resp.code}")
            val obj = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
            val fileObj = obj["files"]?.jsonObject?.get(SYNC_FILENAME)?.jsonObject ?: return null
            val truncated = fileObj["truncated"]?.jsonPrimitive?.contentOrNull == "true"
            val content = if (truncated) {
                val rawUrl = fileObj["raw_url"]?.jsonPrimitive?.contentOrNull
                    ?: throw IOException("Truncated Gist without raw_url")
                http.newCall(ghReq(rawUrl, token).get().build()).execute().use { r2 ->
                    if (!r2.isSuccessful) throw IOException("Raw Gist fetch HTTP ${r2.code}")
                    r2.body?.string().orEmpty()
                }
            } else {
                fileObj["content"]?.jsonPrimitive?.contentOrNull.orEmpty()
            }
            if (content.isBlank()) return null
            return runCatching { json.decodeFromString(SyncSnapshot.serializer(), content) }.getOrNull()
        }
    }

    private fun createGist(token: String, content: String): String {
        val body = buildJsonObject {
            put("description", "Music Player Cloud Sync")
            put("public", false)
            putJsonObject("files") {
                putJsonObject(SYNC_FILENAME) {
                    put("content", content)
                }
            }
        }.toString()
        val req = ghReq("$GITHUB_API/gists", token)
            .post(body.toRequestBody(JSON_MEDIA))
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw IOException("Create Gist HTTP ${resp.code}")
            val obj = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
            return obj["id"]?.jsonPrimitive?.contentOrNull ?: throw IOException("Missing gist id")
        }
    }

    private fun patchGist(token: String, gistId: String, content: String) {
        val body = buildJsonObject {
            putJsonObject("files") {
                putJsonObject(SYNC_FILENAME) {
                    put("content", content)
                }
            }
        }.toString()
        val req = ghReq("$GITHUB_API/gists/$gistId", token)
            .patch(body.toRequestBody(JSON_MEDIA))
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw IOException("Update Gist HTTP ${resp.code}")
        }
    }
}
