package com.oniolivvs.musicplayer.data

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import com.oniolivvs.musicplayer.model.SmartDupGroup
import com.oniolivvs.musicplayer.model.SmartDupItem
import com.oniolivvs.musicplayer.model.SmartMatchKind
import com.oniolivvs.musicplayer.model.SmartTrackInput
import com.oniolivvs.musicplayer.model.normKey
import com.oniolivvs.musicplayer.model.ytIdForPath
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import java.io.File
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * 1:1 Android parity port of Desktop `native/src/smart_dedup.rs`:
 * Hybrid Advanced Anti-Duplicates Engine detecting the SAME song from 2 different
 * YouTube videos or local files:
 *  1. Smart musical metadata + duration analyzer (strips MV/Lyrics/Audio/HD/Topic noise,
 *     protects covers/remixes/nightcore/live/instrumental/language variants, handles CJK).
 *  2. Lightweight perceptual audio fingerprint (Haitsma-Kalker 8-band spectral energy delta,
 *     ±8.2 s lag tolerance) decoded via built-in Android `MediaExtractor` + `MediaCodec`,
 *     with persistent disk cache (`audio_fp_v1.json`).
 */
object SmartDuplicateDetector {
    private const val FP_SAMPLE_RATE = 8000f
    private const val FP_FRAME_LEN = 2048
    private const val FP_HOP_LEN = 512
    private const val FP_MAX_SECONDS = 35
    private const val FP_MAX_LAG_FRAMES = 128
    private const val FP_MIN_OVERLAP_FRAMES = 120
    private const val FP_MATCH_THRESHOLD = 0.82f
    private val FP_BAND_EDGES_HZ = floatArrayOf(80f, 150f, 240f, 370f, 560f, 840f, 1260f, 1900f, 2850f, 3900f)

    private val VERSION_TAGS: List<Pair<String, String>> = listOf(
        "nightcore" to "nightcore",
        "daycore" to "slowed",
        "slowed" to "slowed",
        "sped up" to "spedup",
        "speed up" to "spedup",
        "remix" to "remix",
        "bootleg" to "remix",
        "vip mix" to "remix",
        "club mix" to "remix",
        "dub mix" to "remix",
        "cover" to "cover",
        "fandub" to "cover",
        "acoustic" to "acoustic",
        "unplugged" to "acoustic",
        "instrumental" to "instrumental",
        "off vocal" to "instrumental",
        "off-vocal" to "instrumental",
        "karaoke" to "instrumental",
        "backing track" to "instrumental",
        "no vocal" to "instrumental",
        "acapella" to "acapella",
        "a cappella" to "acapella",
        "live" to "live",
        "concert" to "live",
        "tv size" to "tvsize",
        "tv-size" to "tvsize",
        "short ver" to "short",
        "piano ver" to "piano",
        "piano cover" to "piano",
        "piano solo" to "piano",
        "orchestral" to "orchestral",
        "orchestra ver" to "orchestral",
        "music box" to "musicbox",
        "8-bit" to "8bit",
        "8bit" to "8bit",
        "chiptune" to "8bit",
        "lo-fi" to "lofi",
        "lofi" to "lofi",
        "mashup" to "mashup",
        "medley" to "medley",
        "demo" to "demo",
        "extended" to "extended",
        "english ver" to "lang_en",
        "eng ver" to "lang_en",
        "english cover" to "cover",
        "french ver" to "lang_fr",
        "french cover" to "cover",
        "version française" to "lang_fr",
        "version francaise" to "lang_fr",
        "vf" to "lang_fr",
        "spanish ver" to "lang_es",
        "español" to "lang_es",
        "espanol" to "lang_es",
        "japanese ver" to "lang_ja",
        "jp ver" to "lang_ja",
        "korean ver" to "lang_ko",
        "kr ver" to "lang_ko",
        "male ver" to "male",
        "female ver" to "female",
        "pitched" to "pitched",
        "reverb" to "slowed",
        "bass boosted" to "bassboost",
        "metal ver" to "metal",
        "rock ver" to "rock",
        "synthwave" to "synthwave",
        "eurobeat" to "eurobeat",
    )

    private val NOISE_PHRASES = setOf(
        "official music video", "official lyric video", "official lyrics video",
        "official audio", "official video", "official visualizer", "official mv",
        "official m/v", "official pv", "original 3d mv", "original 2d mv",
        "original mv", "original song", "music video", "lyric video", "lyrics video",
        "color coded lyrics", "color coded", "lyrics", "lyric", "visualizer",
        "audio only", "full version", "full ver.", "full ver", "remastered", "remaster",
        "sub español", "sub espanol", "sub esp", "eng sub", "en sub", "fr sub", "vostfr",
        "romaji", "kanji", "4k", "8k", "hd", "hq", "uhd", "1080p", "60fps",
        "m/v", "mv", "pv", "audio", "explicit", "clean", "cc", "topic", "vevo",
        "auto-generated by youtube",
    )

    private val NOISE_WORDS = setOf(
        "official", "music", "video", "audio", "lyric", "lyrics", "mv", "m/v", "pv", "hd", "hq",
        "4k", "8k", "1080p", "60fps", "full", "ver", "ver.", "version", "visualizer", "original",
        "sub", "subs", "eng", "esp", "es", "fr", "vostfr", "romaji", "kanji", "color", "coded",
        "cc", "3d", "2d", "explicit", "clean", "remaster", "remastered", "only", "with",
        "song", "theme", "ost", "op", "ed",
    )

    private val STOP_TOKENS = setOf(
        "the", "a", "an", "of", "by", "official", "mv", "pv", "hd", "hq", "4k",
        "audio", "lyrics", "lyric", "video", "music",
    )

    private val GENERIC_ARTISTS = setOf(
        "", "unknown", "unknown artist", "artiste inconnu", "youtube",
        "various artists", "various", "none", "n/a",
    )

    private val json = Json { ignoreUnknownKeys = true; isLenient = true }

    @Serializable
    private data class CachedFpEntry(
        val size: Long,
        val mtime: Long,
        val hex: String,
    )

    data class SmartPlaylistMatch(
        val existingPath: String,
        val existingTitle: String,
        val existingArtist: String,
        val matchKind: SmartMatchKind,
        val confidence: Int,
        val reason: String,
    )

    private data class NormalizedTrack(
        val coreTitle: String,
        val titleTokens: List<String>,
        val artistNorm: String,
        val artistTokens: List<String>,
        val versionTags: Set<String>,
    )

    private fun isCjkOrKana(c: Char): Boolean {
        val code = c.code
        return code in 0x3040..0x30FF ||
            code in 0x3400..0x4DBF ||
            code in 0x4E00..0x9FFF ||
            code in 0xAC00..0xD7AF
    }

    private fun foldUnicodePunct(s: String): String {
        val sb = StringBuilder(s.length)
        for (ch in s) {
            val mapped = when (ch) {
                '（', '｟' -> '('
                '）', '｠' -> ')'
                '【', '［', '〔', '「', '『' -> '['
                '】', '］', '〕', '」', '』' -> ']'
                '—', '–', '―', '－' -> '-'
                '／', '｜', '│' -> '/'
                '：' -> ':'
                '＆' -> '&'
                '’', '‘', '´', '`' -> '\''
                '“', '”' -> '"'
                '　' -> ' '
                'à', 'á', 'â', 'ã', 'ä', 'å', 'À', 'Á', 'Â', 'Ã', 'Ä', 'Å' -> 'a'
                'è', 'é', 'ê', 'ë', 'È', 'É', 'Ê', 'Ë' -> 'e'
                'ì', 'í', 'î', 'ï', 'Ì', 'Í', 'Î', 'Ï' -> 'i'
                'ò', 'ó', 'ô', 'õ', 'ö', 'Ò', 'Ó', 'Ô', 'Õ', 'Ö' -> 'o'
                'ù', 'ú', 'û', 'ü', 'Ù', 'Ú', 'Û', 'Ü' -> 'u'
                'ç', 'Ç' -> 'c'
                'ñ', 'Ñ' -> 'n'
                'ý', 'ÿ', 'Ý' -> 'y'
                else -> ch
            }
            sb.append(mapped.lowercaseChar())
        }
        return sb.toString()
    }

    private fun extractVersionTags(folded: String): MutableSet<String> {
        val tags = HashSet<String>()
        val padded = " " + folded.map { c ->
            if (c.isLetterOrDigit() || isCjkOrKana(c) || c == '-') c else ' '
        }.joinToString("") + " "
        for ((needle, canonical) in VERSION_TAGS) {
            if (padded.contains(" $needle ")) tags.add(canonical)
        }
        if ("歌ってみた" in folded || "カバー" in folded || "커버" in folded) tags.add("cover")
        if ("インスト" in folded || "オフボーカル" in folded) tags.add("instrumental")
        if ("リミックス" in folded) tags.add("remix")
        if ("ライブ" in folded) tags.add("live")
        return tags
    }

    private fun stripYtBracketIdAndExt(raw: String): String {
        var s = raw.trim()
        for (ext in listOf(".mp3", ".m4a", ".webm", ".opus", ".flac", ".ogg", ".wav", ".aac", ".wma")) {
            if (s.lowercase().endsWith(ext)) {
                s = s.dropLast(ext.length)
                break
            }
        }
        val trimmed = s.trimEnd()
        if (trimmed.endsWith("]") && trimmed.length >= 13) {
            val open = trimmed.lastIndexOf('[')
            if (open >= 0) {
                val inner = trimmed.substring(open + 1, trimmed.length - 1)
                if (inner.length == 11 && inner.all { it.isLetterOrDigit() || it == '-' || it == '_' }) {
                    s = trimmed.substring(0, open).trimEnd()
                }
            }
        }
        return s
    }

    private fun isBracketNoise(inner: String): Boolean {
        if (inner.isEmpty()) return true
        if (inner.startsWith("feat.") || inner.startsWith("feat ") ||
            inner.startsWith("ft.") || inner.startsWith("ft ") ||
            inner.startsWith("featuring ") || inner.startsWith("prod.") || inner.startsWith("prod ")
        ) return true
        if (inner.length == 4 && inner.all { it.isDigit() }) return true
        val norm = inner.map { c ->
            if (c.isLetterOrDigit() || isCjkOrKana(c) || c == '/' || c == '-') c else ' '
        }.joinToString("").trim().replace(Regex("\\s+"), " ")
        if (norm in NOISE_PHRASES) return true
        val words = norm.split(' ').filter { it.isNotEmpty() }
        return words.isNotEmpty() && words.all { it in NOISE_WORDS }
    }

    private fun stripNoiseBrackets(folded: String): String {
        val sb = StringBuilder(folded.length)
        var i = 0
        while (i < folded.length) {
            val open = folded[i]
            if (open == '(' || open == '[') {
                val close = if (open == '(') ')' else ']'
                val end = folded.indexOf(close, i + 1)
                if (end > i) {
                    val inner = folded.substring(i + 1, end).trim()
                    if (isBracketNoise(inner)) {
                        sb.append(' ')
                    } else {
                        sb.append(' ').append(inner).append(' ')
                    }
                    i = end + 1
                    continue
                }
            }
            sb.append(open)
            i++
        }
        return sb.toString()
    }

    private fun cleanArtist(raw: String): String {
        var s = foldUnicodePunct(raw)
        for (suffix in listOf(" - topic", " topic", " vevo", "vevo", " official", " channel", " music")) {
            if (s.endsWith(suffix)) s = s.dropLast(suffix.length).trim()
        }
        val norm = s.map { c -> if (c.isLetterOrDigit() || isCjkOrKana(c)) c else ' ' }
            .joinToString("").trim().replace(Regex("\\s+"), " ")
        return if (norm in GENERIC_ARTISTS) "" else norm
    }

    private fun stripFeatTail(s: String): String {
        for (marker in listOf(" feat. ", " feat ", " ft. ", " ft ", " featuring ", " prod. ", " prod ")) {
            val idx = s.indexOf(marker)
            if (idx >= 2) return s.substring(0, idx).trim()
        }
        return s
    }

    private fun tokenizeMusical(s: String): List<String> {
        val tokens = mutableListOf<String>()
        val latin = StringBuilder()
        val cjk = mutableListOf<Char>()

        fun flushLatin() {
            if (latin.isNotEmpty()) {
                val w = latin.toString()
                latin.setLength(0)
                if (w !in STOP_TOKENS) tokens.add(w)
            }
        }
        fun flushCjk() {
            if (cjk.isEmpty()) return
            if (cjk.size == 1) {
                tokens.add(cjk[0].toString())
            } else {
                for (i in 0 until cjk.size - 1) {
                    tokens.add("${cjk[i]}${cjk[i + 1]}")
                }
            }
            cjk.clear()
        }

        for (ch in s) {
            when {
                isCjkOrKana(ch) -> {
                    flushLatin()
                    cjk.add(ch)
                }
                ch.isLetterOrDigit() -> {
                    flushCjk()
                    latin.append(ch)
                }
                else -> {
                    flushLatin()
                    flushCjk()
                }
            }
        }
        flushLatin()
        flushCjk()
        return tokens
    }

    private fun normalizeTrack(title: String, artist: String): NormalizedTrack {
        val rawTitle = stripYtBracketIdAndExt(title)
        val foldedTitle = foldUnicodePunct(rawTitle)
        val foldedArtist = foldUnicodePunct(artist)

        val versionTags = extractVersionTags(foldedTitle)
        versionTags.addAll(extractVersionTags(foldedArtist))

        val artistNorm = cleanArtist(artist)
        var t = stripNoiseBrackets(foldedTitle)
        for (phrase in NOISE_PHRASES) {
            if (t.endsWith(" - $phrase")) t = t.dropLast(phrase.length + 3)
            else if (t.endsWith(" / $phrase")) t = t.dropLast(phrase.length + 3)
        }
        t = stripFeatTail(t)

        var core = t
        if (artistNorm.isNotEmpty()) {
            val parts = t.split(" - ").map { it.trim() }.filter { it.isNotEmpty() }
            if (parts.size == 2) {
                val p0 = cleanArtist(parts[0])
                val p1 = cleanArtist(parts[1])
                if (p0 == artistNorm || (p0.isNotEmpty() && (artistNorm.contains(p0) || p0.contains(artistNorm)))) {
                    core = parts[1]
                } else if (p1 == artistNorm || (p1.isNotEmpty() && (artistNorm.contains(p1) || p1.contains(artistNorm)))) {
                    core = parts[0]
                }
            }
        }

        val coreTitle = core.map { c -> if (c.isLetterOrDigit() || isCjkOrKana(c)) c else ' ' }
            .joinToString("").trim().replace(Regex("\\s+"), " ")
        val titleTokens = tokenizeMusical(coreTitle)
        val artistTokens = tokenizeMusical(artistNorm)

        return NormalizedTrack(coreTitle, titleTokens, artistNorm, artistTokens, versionTags)
    }

    private fun tokenJaccardAndContainment(a: List<String>, b: List<String>): Pair<Float, Float> {
        if (a.isEmpty() || b.isEmpty()) return 0f to 0f
        val sa = a.toHashSet()
        val sb = b.toHashSet()
        val inter = sa.count { it in sb }.toFloat()
        val union = (sa.size + sb.size - inter).coerceAtLeast(1f)
        val minSz = min(sa.size, sb.size).coerceAtLeast(1).toFloat()
        return (inter / union) to (inter / minSz)
    }

    private fun normalizedLevenshtein(a: String, b: String): Float {
        val maxLen = max(a.length, b.length)
        if (maxLen == 0) return 0f
        if (a == b) return 1f
        var prev = IntArray(b.length + 1) { it }
        var curr = IntArray(b.length + 1)
        for (i in a.indices) {
            curr[0] = i + 1
            for (j in b.indices) {
                val cost = if (a[i] == b[j]) 0 else 1
                curr[j + 1] = min(min(prev[j + 1] + 1, curr[j] + 1), prev[j] + cost)
            }
            val tmp = prev
            prev = curr
            curr = tmp
        }
        return 1f - (prev[b.length].toFloat() / maxLen.toFloat())
    }

    private fun artistMatchesCombined(artistTokens: List<String>, otherCombined: List<String>): Boolean {
        if (artistTokens.isEmpty() || otherCombined.isEmpty()) return false
        if (tokenJaccardAndContainment(artistTokens, otherCombined).second >= 0.75f) return true
        val otherSet = otherCombined.toHashSet()
        val latin = artistTokens.filter { tok -> tok.all { it.code < 128 && it.isLetterOrDigit() } }
        if (latin.isNotEmpty()) {
            val hit = latin.count { it in otherSet }
            val chars = latin.sumOf { it.length }
            if (hit == latin.size && (latin.size >= 2 || chars >= 4)) return true
        }
        val cjk = artistTokens.filter { tok -> tok.any { isCjkOrKana(it) } }
        if (cjk.size >= 2) {
            val hit = cjk.count { it in otherSet }
            if (hit.toFloat() / cjk.size.toFloat() >= 0.75f) return true
        }
        return false
    }

    private fun evaluateMetadataPair(
        a: SmartTrackInput,
        na: NormalizedTrack,
        b: SmartTrackInput,
        nb: NormalizedTrack,
    ): Pair<Float, String>? {
        if (na.versionTags != nb.versionTags) return null
        if (na.coreTitle.length < 2 || nb.coreTitle.length < 2) return null

        val durDiff: Long? = if (a.durationSecs > 0L && b.durationSecs > 0L) {
            val diff = abs(a.durationSecs - b.durationSecs)
            val minD = min(a.durationSecs, b.durationSecs)
            val maxTol = max(12L, (minD * 0.10).roundToInt().toLong()).coerceAtMost(30L)
            if (diff > maxTol) return null
            diff
        } else null

        // Strip tokens belonging to either artist so sharing an artist (e.g. "MAISONdes -メゾン・デ-")
        // NEVER inflates title similarity between two different songs.
        val artistStop = (na.artistTokens + nb.artistTokens).toHashSet()
        val pureA = na.titleTokens.filter { it !in artistStop }.ifEmpty { na.titleTokens }
        val pureB = nb.titleTokens.filter { it !in artistStop }.ifEmpty { nb.titleTokens }

        val (tJac, tCont) = tokenJaccardAndContainment(pureA, pureB)
        val strSim = normalizedLevenshtein(na.coreTitle, nb.coreTitle)

        val artistMatch = if (na.artistNorm.isNotEmpty() && nb.artistNorm.isNotEmpty()) {
            val (aJac, aCont) = tokenJaccardAndContainment(na.artistTokens, nb.artistTokens)
            aJac >= 0.5f ||
                aCont >= 0.8f ||
                na.artistNorm == nb.artistNorm ||
                artistMatchesCombined(na.artistTokens, nb.artistTokens) ||
                artistMatchesCombined(nb.artistTokens, na.artistTokens)
        } else false

        val artistInOtherTitle = artistMatchesCombined(na.artistTokens, nb.titleTokens) ||
            artistMatchesCombined(nb.artistTokens, na.titleTokens)
        val artistsAligned = artistMatch || artistInOtherTitle
        val bothHaveArtists = na.artistNorm.isNotEmpty() && nb.artistNorm.isNotEmpty()

        val taSet = pureA.toHashSet()
        val sharedPure = pureB.filter { it in taSet }
        val sharedTitleToks = sharedPure.size
        val maxSharedLen = sharedPure.maxOfOrNull { it.length } ?: 0

        // HARD GUARD: zero shared pure-title tokens and dissimilar core titles => NEVER same song
        if (sharedTitleToks == 0 && strSim < 0.78f) return null

        val minToks = min(pureA.size, pureB.size)
        val minChars = min(na.coreTitle.length, nb.coreTitle.length)

        val bilingualContSim = if (tCont >= 0.80f &&
            (sharedTitleToks >= 2 || (sharedTitleToks == 1 && maxSharedLen >= 5 && minToks == 1))
        ) {
            when {
                artistsAligned -> 0.86f
                sharedTitleToks >= 2 && tCont >= 0.90f -> 0.84f
                else -> 0f
            }
        } else 0f

        val titleSim = maxOf(strSim, tJac, bilingualContSim)

        if (minToks <= 1 && minChars <= 5 && !artistsAligned) return null

        if (bothHaveArtists && !artistsAligned) {
            if (titleSim < 0.88f) return null
            if (durDiff != null) {
                if (durDiff > 8L) return null
            } else if (titleSim < 0.94f) {
                return null
            }
        } else if (artistsAligned) {
            // Even with the exact same artist, require genuine title similarity
            if (titleSim < 0.75f) return null
        }

        var score = titleSim
        if (artistsAligned) score = min(0.99f, score + 0.06f)
        if (durDiff != null) {
            if (durDiff <= 3L) score = min(0.99f, score + 0.03f)
        } else {
            score -= 0.04f
        }
        if (score < 0.82f) return null

        val reason = when {
            artistsAligned && durDiff != null -> "Same title & artist (duration ±${durDiff}s)"
            !artistsAligned && durDiff != null -> "Same song title (different uploader · ±${durDiff}s)"
            artistsAligned -> "Same title & artist"
            else -> "Same song title"
        }
        return score to reason
    }

    // ═══ Layer 2: Perceptual Spectral Energy Delta Audio Fingerprint ═══

    private fun fftInPlace(re: FloatArray, im: FloatArray) {
        val n = re.size
        var j = 0
        for (i in 1 until n) {
            var bit = n shr 1
            while ((j and bit) != 0) {
                j = j xor bit
                bit = bit shr 1
            }
            j = j xor bit
            if (i < j) {
                val tr = re[i]; re[i] = re[j]; re[j] = tr
                val ti = im[i]; im[i] = im[j]; im[j] = ti
            }
        }
        var len = 2
        while (len <= n) {
            val half = len shr 1
            val ang = (-2.0 * PI / len).toFloat()
            val wlenRe = cos(ang)
            val wlenIm = sin(ang)
            var start = 0
            while (start < n) {
                var wRe = 1f
                var wIm = 0f
                for (k in 0 until half) {
                    val uRe = re[start + k]
                    val uIm = im[start + k]
                    val vRe = re[start + k + half] * wRe - im[start + k + half] * wIm
                    val vIm = re[start + k + half] * wIm + im[start + k + half] * wRe
                    re[start + k] = uRe + vRe
                    im[start + k] = uIm + vIm
                    re[start + k + half] = uRe - vRe
                    im[start + k + half] = uIm - vIm
                    val nextRe = wRe * wlenRe - wIm * wlenIm
                    val nextIm = wRe * wlenIm + wIm * wlenRe
                    wRe = nextRe
                    wIm = nextIm
                }
                start += len
            }
            len = len shl 1
        }
    }

    fun computePcmFingerprint(mono8k: FloatArray): ByteArray {
        if (mono8k.size < FP_FRAME_LEN + FP_HOP_LEN * 4) return ByteArray(0)
        val hann = FloatArray(FP_FRAME_LEN) { n ->
            (0.5 * (1.0 - cos(2.0 * PI * n / (FP_FRAME_LEN - 1)))).toFloat()
        }
        val binHz = FP_SAMPLE_RATE / FP_FRAME_LEN
        val bandLo = IntArray(9) { b -> floor(FP_BAND_EDGES_HZ[b] / binHz).toInt().coerceIn(1, FP_FRAME_LEN / 2 - 1) }
        val bandHi = IntArray(9) { b -> ceil(FP_BAND_EDGES_HZ[b + 1] / binHz).toInt().coerceIn(bandLo[b] + 1, FP_FRAME_LEN / 2) }

        val numFrames = (mono8k.size - FP_FRAME_LEN) / FP_HOP_LEN + 1
        var prevEnergies: FloatArray? = null
        val out = ByteArray((numFrames - 1).coerceAtLeast(0))
        var outIdx = 0
        val re = FloatArray(FP_FRAME_LEN)
        val im = FloatArray(FP_FRAME_LEN)

        for (f in 0 until numFrames) {
            val start = f * FP_HOP_LEN
            for (i in 0 until FP_FRAME_LEN) {
                re[i] = mono8k[start + i] * hann[i]
                im[i] = 0f
            }
            fftInPlace(re, im)

            val rawPower = FloatArray(9)
            var peak = 1e-8f
            for (b in 0 until 9) {
                var sum = 0f
                for (k in bandLo[b] until bandHi[b]) {
                    sum += re[k] * re[k] + im[k] * im[k]
                }
                rawPower[b] = sum
                if (sum > peak) peak = sum
            }
            val floor = max(peak * 1e-4f, 1e-8f)
            val energies = FloatArray(9) { b -> ln(rawPower[b] + floor) }
            val prev = prevEnergies
            if (prev != null && outIdx < out.size) {
                var byteVal = 0
                for (b in 0 until 8) {
                    val delta = (energies[b] - energies[b + 1]) - (prev[b] - prev[b + 1])
                    if (delta > 0f) byteVal = byteVal or (1 shl b)
                }
                out[outIdx++] = byteVal.toByte()
            }
            prevEnergies = energies
        }
        return if (outIdx == out.size) out else out.copyOf(outIdx)
    }

    fun compareFingerprints(a: ByteArray, b: ByteArray): Float {
        if (a.size < FP_MIN_OVERLAP_FRAMES || b.size < FP_MIN_OVERLAP_FRAMES) return 0f
        var best = 0f
        val maxLag = min(FP_MAX_LAG_FRAMES, a.size - FP_MIN_OVERLAP_FRAMES).coerceAtLeast(0)
        val minLag = max(-FP_MAX_LAG_FRAMES, -(b.size - FP_MIN_OVERLAP_FRAMES)).coerceAtMost(0)

        for (lag in minLag..maxLag) {
            val aStart = if (lag >= 0) lag else 0
            val bStart = if (lag < 0) -lag else 0
            val overlap = min(a.size - aStart, b.size - bStart)
            if (overlap < FP_MIN_OVERLAP_FRAMES) continue
            var diffBits = 0
            for (i in 0 until overlap) {
                val x = (a[aStart + i].toInt() xor b[bStart + i].toInt()) and 0xFF
                diffBits += Integer.bitCount(x)
            }
            val sim = 1f - (diffBits.toFloat() / (overlap * 8).toFloat())
            if (sim > best) best = sim
        }
        return best
    }

    /** Decode a 35 s window of a local Android audio file using MediaExtractor + MediaCodec. */
    fun fingerprintAudioFile(file: File, durationSecs: Long): ByteArray? = runCatching {
        if (!file.isFile || file.length() <= 0L) return@runCatching null
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        try {
            extractor.setDataSource(file.absolutePath)
            var audioTrack = -1
            var format: MediaFormat? = null
            for (i in 0 until extractor.trackCount) {
                val fmt = extractor.getTrackFormat(i)
                val mime = fmt.getString(MediaFormat.KEY_MIME).orEmpty()
                if (mime.startsWith("audio/")) {
                    audioTrack = i
                    format = fmt
                    break
                }
            }
            if (audioTrack < 0 || format == null) return@runCatching null
            val mime = format.getString(MediaFormat.KEY_MIME) ?: return@runCatching null
            var sr = format.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8000)
            var ch = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceAtLeast(1)

            extractor.selectTrack(audioTrack)
            val skipSecs = when {
                durationSecs >= 55L -> 15L
                durationSecs >= 25L -> 5L
                else -> 0L
            }
            if (skipSecs > 0L) {
                extractor.seekTo(skipSecs * 1_000_000L, MediaExtractor.SEEK_TO_CLOSEST_SYNC)
            }

            codec = MediaCodec.createDecoderByType(mime)
            codec.configure(format, null, null, 0)
            codec.start()

            val targetLen = (FP_MAX_SECONDS * FP_SAMPLE_RATE).toInt()
            val mono8k = FloatArray(targetLen)
            var outPos = 0
            var ratio = (sr.toDouble() / FP_SAMPLE_RATE.toDouble()).coerceAtLeast(1.0)
            var accum = 0.0
            var accumCount = 0
            var phase = 0.0

            val info = MediaCodec.BufferInfo()
            var inputDone = false
            var outputDone = false
            var emptyLoops = 0
            val deadlineNs = System.nanoTime() + 4_000_000_000L

            while (!outputDone && outPos < targetLen && emptyLoops < 80 && System.nanoTime() < deadlineNs) {
                if (!inputDone) {
                    val inIdx = codec.dequeueInputBuffer(10_000L)
                    if (inIdx >= 0) {
                        val inBuf = codec.getInputBuffer(inIdx)
                        val sampleSize = if (inBuf != null) extractor.readSampleData(inBuf, 0) else -1
                        if (sampleSize < 0) {
                            codec.queueInputBuffer(inIdx, 0, 0, 0L, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            inputDone = true
                        } else {
                            codec.queueInputBuffer(inIdx, 0, sampleSize, extractor.sampleTime, 0)
                            extractor.advance()
                        }
                    }
                }
                val outIdx = codec.dequeueOutputBuffer(info, 10_000L)
                if (outIdx >= 0) {
                    emptyLoops = 0
                    val outBuf = codec.getOutputBuffer(outIdx)
                    if (outBuf != null && info.size > 0) {
                        outBuf.position(info.offset)
                        outBuf.limit(info.offset + info.size)
                        val shortBuf = outBuf.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                        val totalShorts = shortBuf.remaining()
                        var idx = 0
                        while (idx + ch <= totalShorts && outPos < targetLen) {
                            var sum = 0.0
                            for (c in 0 until ch) {
                                sum += shortBuf.get(idx + c).toDouble() / 32768.0
                            }
                            idx += ch
                            accum += sum / ch
                            accumCount++
                            phase += 1.0
                            if (phase >= ratio) {
                                mono8k[outPos++] = (accum / accumCount.coerceAtLeast(1)).toFloat()
                                accum = 0.0
                                accumCount = 0
                                phase -= ratio
                            }
                        }
                    }
                    codec.releaseOutputBuffer(outIdx, false)
                    if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) outputDone = true
                } else if (outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    val ofmt = codec.outputFormat
                    if (ofmt.containsKey(MediaFormat.KEY_SAMPLE_RATE)) {
                        sr = ofmt.getInteger(MediaFormat.KEY_SAMPLE_RATE).coerceAtLeast(8000)
                        ratio = (sr.toDouble() / FP_SAMPLE_RATE.toDouble()).coerceAtLeast(1.0)
                    }
                    if (ofmt.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) {
                        ch = ofmt.getInteger(MediaFormat.KEY_CHANNEL_COUNT).coerceAtLeast(1)
                    }
                } else {
                    emptyLoops++
                }
            }
            val trimmed = if (outPos == targetLen) mono8k else mono8k.copyOf(outPos)
            val fp = computePcmFingerprint(trimmed)
            if (fp.size >= FP_MIN_OVERLAP_FRAMES) fp else null
        } finally {
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
            runCatching { extractor.release() }
        }
    }.getOrNull()

    private fun bytesToHex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private fun hexToBytes(hex: String): ByteArray? {
        if (hex.length % 2 != 0) return null
        return runCatching {
            ByteArray(hex.length / 2) { i -> hex.substring(i * 2, i * 2 + 2).toInt(16).toByte() }
        }.getOrNull()
    }

    private fun loadCache(cacheFile: File?): MutableMap<String, CachedFpEntry> {
        if (cacheFile == null || !cacheFile.isFile) return LinkedHashMap()
        return runCatching {
            json.decodeFromString(
                MapSerializer(String.serializer(), CachedFpEntry.serializer()),
                cacheFile.readText(),
            ).toMutableMap()
        }.getOrDefault(LinkedHashMap())
    }

    private fun saveCache(cacheFile: File?, cache: Map<String, CachedFpEntry>) {
        if (cacheFile == null) return
        runCatching {
            cacheFile.parentFile?.mkdirs()
            cacheFile.writeText(
                json.encodeToString(
                    MapSerializer(String.serializer(), CachedFpEntry.serializer()),
                    cache,
                )
            )
        }
    }

    fun findPlaylistDuplicate(
        candidate: SmartTrackInput,
        existing: List<SmartTrackInput>,
    ): SmartPlaylistMatch? {
        if (existing.isEmpty()) return null
        val candNorm = normKey(candidate.path)
        val candYt = candidate.ytId ?: ytIdForPath(candidate.path)
        val candNt = normalizeTrack(candidate.title, candidate.artist)
        var best: SmartPlaylistMatch? = null

        for (ex in existing) {
            if (normKey(ex.path) == candNorm) {
                return SmartPlaylistMatch(ex.path, ex.title, ex.artist, SmartMatchKind.SAME_VIDEO, 100, "Exact same track")
            }
            val exYt = ex.ytId ?: ytIdForPath(ex.path)
            if (!candYt.isNullOrBlank() && candYt == exYt) {
                return SmartPlaylistMatch(ex.path, ex.title, ex.artist, SmartMatchKind.SAME_VIDEO, 100, "Same YouTube ID ($candYt)")
            }
            val exNt = normalizeTrack(ex.title, ex.artist)
            val hit = evaluateMetadataPair(candidate, candNt, ex, exNt)
            if (hit != null) {
                val conf = (hit.first * 100f).roundToInt().coerceIn(82, 99)
                if (best == null || conf > best.confidence) {
                    best = SmartPlaylistMatch(ex.path, ex.title, ex.artist, SmartMatchKind.METADATA, conf, hit.second)
                }
            }
        }
        return best
    }

    fun findSmartDuplicates(
        tracks: List<SmartTrackInput>,
        includeAudioFp: Boolean,
        cacheFile: File? = null,
        onProgress: (phase: String, done: Int, total: Int) -> Unit = { _, _, _ -> },
    ): List<SmartDupGroup> {
        val n = tracks.size
        if (n < 2) {
            onProgress("Done", 1, 1)
            return emptyList()
        }

        onProgress("Indexing song titles & artists…", 0, n)
        val normalized = tracks.mapIndexed { idx, t ->
            if (idx % 128 == 0) onProgress("Indexing song titles & artists…", idx, n)
            normalizeTrack(t.title, t.artist)
        }
        val normPaths = tracks.map { normKey(it.path) }
        val ytIds = tracks.map { it.ytId ?: ytIdForPath(it.path) }

        val localIndices = tracks.indices.filter { !tracks[it].isOnline && File(tracks[it].localFilePath.ifBlank { tracks[it].path }).isFile }
        val fps = arrayOfNulls<ByteArray>(n)

        if (includeAudioFp && localIndices.size >= 2) {
            val cache = loadCache(cacheFile)
            var dirty = false
            val totalLocal = localIndices.size
            for ((step, i) in localIndices.withIndex()) {
                val t = tracks[i]
                if (step % 4 == 0 || step + 1 == totalLocal) {
                    onProgress("Fingerprinting local audio (${step + 1}/$totalLocal)…", step + 1, totalLocal)
                }
                val diskPath = t.localFilePath.ifBlank { t.path }
                val f = File(diskPath)
                if (!f.isFile) continue
                val sz = f.length()
                val mtime = f.lastModified() / 1000L
                val key = normKey(diskPath)
                val cached = cache[key]
                if (cached != null && cached.size == sz && cached.mtime == mtime) {
                    val decoded = hexToBytes(cached.hex)
                    if (decoded != null) {
                        fps[i] = decoded
                        continue
                    }
                }
                val computed = fingerprintAudioFile(f, t.durationSecs)
                if (computed != null) {
                    cache[key] = CachedFpEntry(sz, mtime, bytesToHex(computed))
                    dirty = true
                    fps[i] = computed
                }
            }
            if (dirty) saveCache(cacheFile, cache)
        }

        // Fast inverted candidate index (YouTube ID + title tokens + short-title prefix)
        val candidatePairs = HashSet<Long>()
        fun addPair(a: Int, b: Int) {
            val lo = min(a, b).toLong()
            val hi = max(a, b).toLong()
            candidatePairs.add((lo shl 32) or hi)
        }
        val ytBuckets = HashMap<String, MutableList<Int>>()
        val tokBuckets = HashMap<String, MutableList<Int>>()
        val prefixBuckets = HashMap<Char, MutableList<Int>>()
        for (i in 0 until n) {
            ytIds[i]?.let { ytBuckets.getOrPut(it) { mutableListOf() }.add(i) }
            for (tok in normalized[i].titleTokens) {
                tokBuckets.getOrPut(tok) { mutableListOf() }.add(i)
            }
            if (normalized[i].coreTitle.isNotEmpty() && normalized[i].titleTokens.size <= 2) {
                prefixBuckets.getOrPut(normalized[i].coreTitle[0]) { mutableListOf() }.add(i)
            }
        }
        for (list in ytBuckets.values) {
            if (list.size >= 2) {
                for (a in list.indices) for (b in a + 1 until list.size) addPair(list[a], list[b])
            }
        }
        for (list in tokBuckets.values) {
            if (list.size in 2..250) {
                for (a in list.indices) for (b in a + 1 until list.size) addPair(list[a], list[b])
            }
        }
        for (list in prefixBuckets.values) {
            if (list.size in 2..200) {
                for (a in list.indices) for (b in a + 1 until list.size) {
                    val i = list[a]
                    val j = list[b]
                    if (abs(normalized[i].coreTitle.length - normalized[j].coreTitle.length) <= 2) {
                        addPair(i, j)
                    }
                }
            }
        }

        data class Edge(val a: Int, val b: Int, var kind: SmartMatchKind, var conf: Int, var reason: String)
        val edgeMap = HashMap<Long, Edge>()
        fun pairKey(x: Int, y: Int): Long = (min(x, y).toLong() shl 32) or max(x, y).toLong()

        val candList = candidatePairs.toList()
        val totalMeta = candList.size.coerceAtLeast(1)
        for ((step, pk) in candList.withIndex()) {
            if (step % 512 == 0) {
                onProgress("Comparing song titles (${step + 1}/$totalMeta)…", step + 1, totalMeta)
            }
            val i = (pk ushr 32).toInt()
            val j = (pk and 0xFFFFFFFFL).toInt()
            if (normPaths[i] == normPaths[j]) continue

            val idI = ytIds[i]
            val idJ = ytIds[j]
            if (!idI.isNullOrBlank() && idI == idJ) {
                edgeMap[pk] = Edge(i, j, SmartMatchKind.SAME_VIDEO, 100, "Same YouTube ID ($idI)")
                continue
            }
            val metaHit = evaluateMetadataPair(tracks[i], normalized[i], tracks[j], normalized[j])
            if (metaHit != null) {
                val pct = (metaHit.first * 100f).roundToInt().coerceIn(82, 99)
                edgeMap[pk] = Edge(i, j, SmartMatchKind.METADATA, pct, metaHit.second)
            }
        }

        // Fast Shazam/Haitsma-Kalker 16-bit sub-fingerprint lag index for O(N) audio comparison
        val fpIndices = (0 until n).filter { fps[it] != null }
        if (includeAudioFp && fpIndices.size >= 2) {
            val fpN = fpIndices.size
            onProgress("Indexing audio fingerprints…", 0, fpN)
            val subBuckets = HashMap<Int, MutableList<Long>>()
            for ((posIdx, ti) in fpIndices.withIndex()) {
                if (posIdx % 64 == 0) onProgress("Indexing audio fingerprints (${posIdx + 1}/$fpN)…", posIdx + 1, fpN)
                val fp = fps[ti] ?: continue
                val maxK = (fp.size - 1).coerceAtMost(65535)
                for (k in 0 until maxK) {
                    val sub = ((fp[k].toInt() and 0xFF) shl 8) or (fp[k + 1].toInt() and 0xFF)
                    if (sub == 0x0000 || sub == 0xFFFF) continue
                    val packed = (posIdx.toLong() shl 16) or k.toLong()
                    subBuckets.getOrPut(sub) { mutableListOf() }.add(packed)
                }
            }

            val audioCandPairs = HashSet<Long>()
            val maxBucketLen = (fpN / 6).coerceIn(120, 450)
            for ((ii, ti) in fpIndices.withIndex()) {
                if (ii % 32 == 0 || ii + 1 == fpN) {
                    onProgress("Matching audio fingerprints (${ii + 1}/$fpN)…", ii + 1, fpN)
                }
                val fp = fps[ti] ?: continue
                val maxK = (fp.size - 1).coerceAtMost(65535)
                val lagVotes = HashMap<Long, Int>()
                for (k in 0 until maxK) {
                    val sub = ((fp[k].toInt() and 0xFF) shl 8) or (fp[k + 1].toInt() and 0xFF)
                    if (sub == 0x0000 || sub == 0xFFFF) continue
                    val bucket = subBuckets[sub] ?: continue
                    if (bucket.size < 2 || bucket.size > maxBucketLen) continue
                    for (entry in bucket) {
                        val jj = (entry ushr 16).toInt()
                        if (jj <= ii) continue
                        val kj = (entry and 0xFFFFL).toInt()
                        val lag = k - kj
                        if (abs(lag) <= FP_MAX_LAG_FRAMES) {
                            val lagBin = (lag shr 1) + 4096
                            val vKey = (jj.toLong() shl 16) or (lagBin.toLong() and 0xFFFFL)
                            val cnt = (lagVotes[vKey] ?: 0) + 1
                            lagVotes[vKey] = cnt
                            if (cnt == 2) {
                                audioCandPairs.add(pairKey(ti, fpIndices[jj]))
                            }
                        }
                    }
                }
            }
            for (pk in edgeMap.keys) {
                val a = (pk ushr 32).toInt()
                val b = (pk and 0xFFFFFFFFL).toInt()
                if (fps[a] != null && fps[b] != null) audioCandPairs.add(pk)
            }

            val audioList = audioCandPairs.toList()
            val totalAc = audioList.size.coerceAtLeast(1)
            for ((step, pk) in audioList.withIndex()) {
                if (step % 32 == 0 || step + 1 == totalAc) {
                    onProgress("Verifying audio matches (${step + 1}/$totalAc)…", step + 1, totalAc)
                }
                val lo = (pk ushr 32).toInt()
                val hi = (pk and 0xFFFFFFFFL).toInt()
                if (normPaths[lo] == normPaths[hi]) continue
                val existing = edgeMap[pk]
                if (existing?.kind == SmartMatchKind.SAME_VIDEO) continue
                val durOk = if (tracks[lo].durationSecs > 0L && tracks[hi].durationSecs > 0L) {
                    val diff = abs(tracks[lo].durationSecs - tracks[hi].durationSecs)
                    val minD = min(tracks[lo].durationSecs, tracks[hi].durationSecs)
                    diff <= max(25L, (minD * 0.20).roundToInt().toLong())
                } else true
                if (!durOk) continue
                val fa = fps[lo] ?: continue
                val fb = fps[hi] ?: continue
                val s = compareFingerprints(fa, fb)
                if (s >= FP_MATCH_THRESHOLD) {
                    val apct = (s * 100f).roundToInt()
                    if (existing != null) {
                        val ms = existing.conf / 100f
                        existing.kind = SmartMatchKind.HYBRID
                        existing.conf = ((ms * 0.45f + s * 0.55f) * 100f).roundToInt().coerceIn(84, 99)
                        existing.reason = "${existing.reason} · Audio $apct%"
                    } else {
                        edgeMap[pk] = Edge(
                            lo,
                            hi,
                            SmartMatchKind.AUDIO,
                            apct.coerceIn(82, 99),
                            "Same audio fingerprint ($apct%) — different video/title",
                        )
                    }
                }
            }
        }

        onProgress("Grouping verified duplicate songs…", 95, 100)

        fun kindRank(k: SmartMatchKind) = when (k) {
            SmartMatchKind.SAME_VIDEO -> 4
            SmartMatchKind.HYBRID -> 3
            SmartMatchKind.AUDIO -> 2
            SmartMatchKind.METADATA -> 1
        }
        val sortedEdges = edgeMap.values.sortedWith(
            compareByDescending<Edge> { it.conf }.thenByDescending { kindRank(it.kind) }
        )

        class Cluster(val anchor: Int, val members: MutableList<Int>)
        val clusters = mutableListOf<Cluster>()
        val clusterOf = IntArray(n) { -1 }

        for (e in sortedEdges) {
            val ca = clusterOf[e.a]
            val cb = clusterOf[e.b]
            when {
                ca == -1 && cb == -1 -> {
                    val cid = clusters.size
                    clusters.add(Cluster(e.a, mutableListOf(e.a, e.b)))
                    clusterOf[e.a] = cid
                    clusterOf[e.b] = cid
                }
                ca != -1 && cb == -1 -> {
                    if (edgeMap.containsKey(pairKey(clusters[ca].anchor, e.b))) {
                        clusters[ca].members.add(e.b)
                        clusterOf[e.b] = ca
                    }
                }
                ca == -1 && cb != -1 -> {
                    if (edgeMap.containsKey(pairKey(clusters[cb].anchor, e.a))) {
                        clusters[cb].members.add(e.a)
                        clusterOf[e.a] = cb
                    }
                }
            }
        }

        val groups = mutableListOf<SmartDupGroup>()
        for (cl in clusters) {
            val members = cl.members
            if (members.size < 2) continue
            members.sortWith(
                compareBy<Int> { tracks[it].isOnline }
                    .thenByDescending { tracks[it].playlists.size }
                    .thenByDescending { tracks[it].isFavorite }
                    .thenByDescending { tracks[it].playCount }
                    .thenByDescending { tracks[it].fileBytes }
                    .thenBy { tracks[it].path }
            )
            var bestKind = SmartMatchKind.METADATA
            var bestConf = 0
            var bestReason = ""
            for (i in members.indices) {
                for (j in i + 1 until members.size) {
                    val e = edgeMap[pairKey(members[i], members[j])] ?: continue
                    if (e.conf > bestConf || (e.conf == bestConf && kindRank(e.kind) > kindRank(bestKind))) {
                        bestConf = e.conf
                        bestKind = e.kind
                        bestReason = e.reason
                    }
                }
            }
            val items = members.mapIndexed { idx, ti ->
                val t = tracks[ti]
                SmartDupItem(
                    path = t.path,
                    localFilePath = t.localFilePath,
                    title = t.title,
                    artist = t.artist,
                    durationSecs = t.durationSecs,
                    isOnline = t.isOnline,
                    fileBytes = t.fileBytes,
                    ext = t.ext,
                    ytId = t.ytId,
                    playlists = t.playlists,
                    playCount = t.playCount,
                    isFavorite = t.isFavorite,
                    remove = idx > 0,
                )
            }
            groups.add(SmartDupGroup(bestKind, bestConf, bestReason, items))
        }
        onProgress("Done", 100, 100)
        return groups.sortedWith(compareByDescending<SmartDupGroup> { it.confidence }.thenByDescending { it.items.size })
    }
}
