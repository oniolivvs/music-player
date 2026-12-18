package com.oniolivvs.musicplayer.data

import android.content.ContentUris
import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.MediaStore
import com.oniolivvs.musicplayer.model.Track
import com.oniolivvs.musicplayer.model.isValidVideoId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.util.regex.Pattern

/**
 * Scans device local music via Android `MediaStore.Audio.Media` AND the app's own
 * offline downloads directory (`filesDir/downloads`), merging any downloaded `.m4a`
 * tracks cleanly with their YouTube IDs so online tracks upgrade transparently to offline.
 */
class LocalLibraryScanner(private val context: Context) {

    companion object {
        private val AUDIO_EXTS = setOf("mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "webm")
        private val BRACKET_ID = Pattern.compile("\\[([A-Za-z0-9_-]{11})]\\.[a-z0-9]{2,5}$", Pattern.CASE_INSENSITIVE)
        private val ALBUM_ART_URI = Uri.parse("content://media/external/audio/albumart")

        fun extractBracketVideoId(filename: String): String? {
            val m = BRACKET_ID.matcher(filename)
            return if (m.find()) m.group(1)?.takeIf { isValidVideoId(it) } else null
        }
    }

    val downloadsDir: File
        get() = File(context.filesDir, "downloads").apply { if (!exists()) mkdirs() }

    suspend fun scanAll(): List<Track> = withContext(Dispatchers.IO) {
        val out = LinkedHashMap<String, Track>()

        // 1. Offline downloaded files in app-managed storage (always readable without runtime permission)
        scanDownloadsDir().forEach { track ->
            out[track.path] = track
        }

        // 2. Device shared audio via MediaStore (requires READ_MEDIA_AUDIO / READ_EXTERNAL_STORAGE)
        runCatching { scanMediaStore() }.getOrDefault(emptyList()).forEach { track ->
            if (!out.containsKey(track.path)) {
                out[track.path] = track
            }
        }

        out.values.toList()
    }

    private fun scanDownloadsDir(): List<Track> {
        val files = downloadsDir.listFiles()
            ?.filter { it.isFile && it.length() > 1024 && it.extension.lowercase() in AUDIO_EXTS }
            ?.sortedByDescending { it.lastModified() }
            ?: return emptyList()

        return files.mapNotNull { file ->
            val videoId = extractBracketVideoId(file.name)
            val meta = probeFileMeta(file)
            val stem = file.nameWithoutExtension
                .replace(Regex("\\s*\\[[A-Za-z0-9_-]{11}]$"), "")
                .trim()
            val (fallbackArtist, fallbackTitle) = if (stem.contains(" - ")) {
                stem.substringBefore(" - ").trim() to stem.substringAfter(" - ").trim()
            } else {
                "" to stem
            }
            val key = if (videoId != null) "yt:$videoId" else file.absolutePath
            Track(
                path = key,
                title = meta.title.ifBlank { fallbackTitle.ifBlank { file.nameWithoutExtension } },
                artist = meta.artist.ifBlank { fallbackArtist },
                album = meta.album,
                durationSecs = meta.durationSecs,
                thumbnail = videoId?.let { "https://i.ytimg.com/vi/$it/hqdefault.jpg" }.orEmpty(),
                localFile = file.absolutePath,
            )
        }
    }

    private fun scanMediaStore(): List<Track> {
        val list = mutableListOf<Track>()
        val projection = arrayOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.ALBUM_ID,
            MediaStore.Audio.Media.DURATION,
            MediaStore.Audio.Media.DISPLAY_NAME,
            MediaStore.Audio.Media.IS_MUSIC,
        )
        val selection = "${MediaStore.Audio.Media.DURATION} >= 10000"
        val sortOrder = "${MediaStore.Audio.Media.DATE_ADDED} DESC"

        context.contentResolver.query(
            MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
            projection,
            selection,
            null,
            sortOrder,
        )?.use { cursor ->
            val idCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media._ID)
            val titleCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.TITLE)
            val artistCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ARTIST)
            val albumCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM)
            val albumIdCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM_ID)
            val durCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.DURATION)
            val nameCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.DISPLAY_NAME)
            val musicCol = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.IS_MUSIC)

            while (cursor.moveToNext()) {
                val isMusic = cursor.getInt(musicCol) != 0
                val durMs = cursor.getLong(durCol)
                if (!isMusic && durMs < 20_000L) continue

                val id = cursor.getLong(idCol)
                val contentUri = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id)
                val albumId = cursor.getLong(albumIdCol)
                val artUri = if (albumId > 0L) {
                    ContentUris.withAppendedId(ALBUM_ART_URI, albumId).toString()
                } else {
                    ""
                }
                val rawArtist = cursor.getString(artistCol).orEmpty()
                val cleanArtist = if (rawArtist == "<unknown>") "" else rawArtist
                val rawAlbum = cursor.getString(albumCol).orEmpty()
                val cleanAlbum = if (rawAlbum == "<unknown>") "" else rawAlbum
                val displayName = cursor.getString(nameCol).orEmpty()
                val rawTitle = cursor.getString(titleCol).orEmpty()

                list.add(
                    Track(
                        path = contentUri.toString(),
                        title = rawTitle.ifBlank { displayName.substringBeforeLast('.') },
                        artist = cleanArtist,
                        album = cleanAlbum,
                        durationSecs = durMs / 1000L,
                        thumbnail = artUri,
                        contentUri = contentUri.toString(),
                    )
                )
            }
        }
        return list
    }

    private data class ProbedMeta(val title: String, val artist: String, val album: String, val durationSecs: Long)

    private fun probeFileMeta(file: File): ProbedMeta {
        val mmr = MediaMetadataRetriever()
        return try {
            mmr.setDataSource(file.absolutePath)
            val title = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE).orEmpty().trim()
            val artist = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST).orEmpty().trim()
            val album = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM).orEmpty().trim()
            val durMs = mmr.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0L
            ProbedMeta(title, artist, album, durMs / 1000L)
        } catch (_: Exception) {
            ProbedMeta("", "", "", 0L)
        } finally {
            runCatching { mmr.release() }
        }
    }
}
