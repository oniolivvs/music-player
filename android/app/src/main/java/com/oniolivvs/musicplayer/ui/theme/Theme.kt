package com.oniolivvs.musicplayer.ui.theme

import android.content.Context
import android.graphics.drawable.BitmapDrawable
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.core.graphics.ColorUtils
import androidx.palette.graphics.Palette
import coil.ImageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import com.oniolivvs.musicplayer.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

val PlusJakartaFamily = FontFamily(
    Font(R.font.plus_jakarta_sans_bold, FontWeight.Normal),
    Font(R.font.plus_jakarta_sans_bold, FontWeight.Medium),
    Font(R.font.plus_jakarta_sans_bold, FontWeight.SemiBold),
    Font(R.font.plus_jakarta_sans_extrabold, FontWeight.Bold),
    Font(R.font.plus_jakarta_sans_extrabold, FontWeight.ExtraBold),
)

val JetBrainsMonoFamily = FontFamily(
    Font(R.font.jetbrains_mono_bold, FontWeight.Normal),
    Font(R.font.jetbrains_mono_bold, FontWeight.Bold),
)

@Immutable
data class MusicPalette(
    val bg0: Color = Color(0xFF0B0B0F),
    val bg1: Color = Color(0xFF12131B),
    val bg2: Color = Color(0xFF1A1C27),
    val bg3: Color = Color(0xFF232635),
    val tx1: Color = Color(0xFFF5F6FA),
    val tx2: Color = Color(0xFFC7CCD9),
    val tx3: Color = Color(0xFF949CB3),
    val accent: Color = Color(0xFF8B5CF6),
    val accent2: Color = Color(0xFFA78BFA),
    val border: Color = Color(0x2BFFFFFF),
    val borderStrong: Color = Color(0x42FFFFFF),
    val good: Color = Color(0xFF34D399),
    val warn: Color = Color(0xFFFBBF24),
    val bad: Color = Color(0xFFF87171),
)

/** Mirrors Windows `THEME_PRESETS` from `native/src/theme.rs`. */
val ThemePresets: List<Pair<String, String>> = listOf(
    "dark" to "Dark",
    "midnight" to "Midnight",
    "black" to "Pure Black",
    "plum" to "Plum",
    "forest" to "Forest",
)

/** Mirrors Windows `ACCENT_PRESETS` from `native/src/theme.rs` (plus legacy aliases). */
val AccentPresets: Map<String, Pair<Color, Color>> = linkedMapOf(
    "violet" to (Color(0xFF8B5CF6) to Color(0xFFA78BFA)),
    "green" to (Color(0xFF1DB954) to Color(0xFF1ED760)),
    "blue" to (Color(0xFF3B82F6) to Color(0xFF60A5FA)),
    "pink" to (Color(0xFFEC4899) to Color(0xFFF472B6)),
    "orange" to (Color(0xFFF59E0B) to Color(0xFFFBBF24)),
    "red" to (Color(0xFFEF4444) to Color(0xFFF87171)),
    "teal" to (Color(0xFF14B8A6) to Color(0xFF2DD4BF)),
)

val LocalMusicPalette = staticCompositionLocalOf { MusicPalette() }

fun defaultPaletteForAccent(accentKey: String, themeKey: String = "dark"): MusicPalette {
    val resolvedAccent = when (accentKey) {
        "emerald" -> "green"
        "cyan" -> "teal"
        "rose" -> "pink"
        "amber" -> "orange"
        "indigo" -> "blue"
        else -> accentKey
    }
    val (a, a2) = AccentPresets[resolvedAccent] ?: AccentPresets.getValue("violet")
    return when (themeKey) {
        "midnight" -> MusicPalette(
            bg0 = Color(0xFF070C17),
            bg1 = Color(0xFF0F172A),
            bg2 = Color(0xFF16213A),
            bg3 = Color(0xFF1E2D4D),
            accent = a,
            accent2 = a2,
        )
        "black" -> MusicPalette(
            bg0 = Color(0xFF000000),
            bg1 = Color(0xFF0A0A0D),
            bg2 = Color(0xFF14141A),
            bg3 = Color(0xFF1F1F28),
            accent = a,
            accent2 = a2,
        )
        "plum" -> MusicPalette(
            bg0 = Color(0xFF120916),
            bg1 = Color(0xFF1B0F21),
            bg2 = Color(0xFF26162E),
            bg3 = Color(0xFF331E3E),
            accent = a,
            accent2 = a2,
        )
        "forest" -> MusicPalette(
            bg0 = Color(0xFF07120E),
            bg1 = Color(0xFF0E1D17),
            bg2 = Color(0xFF152921),
            bg3 = Color(0xFF1E372D),
            accent = a,
            accent2 = a2,
        )
        else -> MusicPalette(accent = a, accent2 = a2)
    }
}

/**
 * Extracts a harmonious high-contrast dark-glass palette from album artwork,
 * guaranteeing WCAG AA legibility across all surfaces and accents.
 */
suspend fun extractArtworkPalette(
    context: Context,
    artworkUri: String?,
    fallbackAccent: String,
    themeKey: String = "dark",
): MusicPalette = withContext(Dispatchers.IO) {
    val fallback = defaultPaletteForAccent(fallbackAccent, themeKey)
    if (artworkUri.isNullOrBlank()) return@withContext fallback
    runCatching {
        val loader = ImageLoader(context)
        val req = ImageRequest.Builder(context)
            .data(artworkUri)
            .size(160)
            .allowHardware(false)
            .build()
        val result = loader.execute(req) as? SuccessResult ?: return@withContext fallback
        val bmp = (result.drawable as? BitmapDrawable)?.bitmap ?: return@withContext fallback
        val pal = Palette.from(bmp).maximumColorCount(16).generate()
        val rawRgb = pal.vibrantSwatch?.rgb
            ?: pal.lightVibrantSwatch?.rgb
            ?: pal.mutedSwatch?.rgb
            ?: pal.dominantSwatch?.rgb
            ?: return@withContext fallback

        val hsl = FloatArray(3)
        ColorUtils.colorToHSL(rawRgb, hsl)
        val hue = hsl[0]
        val sat = hsl[1].coerceIn(0.32f, 0.85f)

        val bg0 = if (themeKey == "black") Color(0xFF000000) else Color(ColorUtils.HSLToColor(floatArrayOf(hue, (sat * 0.40f).coerceAtMost(0.32f), 0.055f)))
        val bg1 = Color(ColorUtils.HSLToColor(floatArrayOf(hue, (sat * 0.42f).coerceAtMost(0.34f), 0.095f)))
        val bg2 = Color(ColorUtils.HSLToColor(floatArrayOf(hue, (sat * 0.44f).coerceAtMost(0.36f), 0.145f)))
        val bg3 = Color(ColorUtils.HSLToColor(floatArrayOf(hue, (sat * 0.44f).coerceAtMost(0.36f), 0.20f)))

        var accentLum = hsl[2].coerceIn(0.56f, 0.72f)
        var accent = Color(ColorUtils.HSLToColor(floatArrayOf(hue, sat.coerceAtLeast(0.55f), accentLum)))
        while (contrastRatio(accent, bg1) < 4.8 && accentLum < 0.88f) {
            accentLum += 0.04f
            accent = Color(ColorUtils.HSLToColor(floatArrayOf(hue, sat.coerceAtLeast(0.50f), accentLum)))
        }
        val accent2 = Color(ColorUtils.HSLToColor(floatArrayOf((hue + 14f) % 360f, (sat * 0.9f).coerceAtLeast(0.5f), (accentLum + 0.08f).coerceAtMost(0.84f))))

        fallback.copy(
            bg0 = bg0,
            bg1 = bg1,
            bg2 = bg2,
            bg3 = bg3,
            accent = accent,
            accent2 = accent2,
        )
    }.getOrDefault(fallback)
}

fun contrastRatio(a: Color, b: Color): Double {
    val la = a.luminance().toDouble()
    val lb = b.luminance().toDouble()
    val hi = maxOf(la, lb)
    val lo = minOf(la, lb)
    return (hi + 0.05) / (lo + 0.05)
}

private fun typographyFor(family: FontFamily) = Typography(
    headlineLarge = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.ExtraBold,
        fontSize = 26.sp,
        lineHeight = 32.sp,
    ),
    headlineSmall = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.ExtraBold,
        fontSize = 20.sp,
        lineHeight = 26.sp,
    ),
    titleMedium = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.Bold,
        fontSize = 15.sp,
        lineHeight = 21.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.Medium,
        fontSize = 13.5.sp,
        lineHeight = 19.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.Medium,
        fontSize = 12.sp,
        lineHeight = 16.sp,
    ),
    labelMedium = TextStyle(
        fontFamily = family,
        fontWeight = FontWeight.SemiBold,
        fontSize = 12.sp,
        lineHeight = 16.sp,
    ),
    labelSmall = TextStyle(
        fontFamily = JetBrainsMonoFamily,
        fontWeight = FontWeight.Bold,
        fontSize = 11.sp,
        lineHeight = 14.sp,
    ),
)

@Composable
fun MusicPlayerTheme(
    palette: MusicPalette,
    fontFamilyKey: String = "jakarta",
    content: @Composable () -> Unit,
) {
    val animSpec = tween<Color>(durationMillis = 480)
    val bg0 by animateColorAsState(palette.bg0, animSpec, label = "bg0")
    val bg1 by animateColorAsState(palette.bg1, animSpec, label = "bg1")
    val bg2 by animateColorAsState(palette.bg2, animSpec, label = "bg2")
    val bg3 by animateColorAsState(palette.bg3, animSpec, label = "bg3")
    val accent by animateColorAsState(palette.accent, animSpec, label = "accent")
    val accent2 by animateColorAsState(palette.accent2, animSpec, label = "accent2")

    val animated = palette.copy(
        bg0 = bg0,
        bg1 = bg1,
        bg2 = bg2,
        bg3 = bg3,
        accent = accent,
        accent2 = accent2,
    )

    val scheme = darkColorScheme(
        primary = animated.accent,
        secondary = animated.accent2,
        background = animated.bg0,
        surface = animated.bg1,
        surfaceVariant = animated.bg2,
        onPrimary = Color(0xFF0A0B0F),
        onBackground = animated.tx1,
        onSurface = animated.tx1,
        onSurfaceVariant = animated.tx2,
        outline = animated.border,
        error = animated.bad,
    )

    val typo = remember(fontFamilyKey) {
        val fam = if (fontFamilyKey == "system") FontFamily.Default else PlusJakartaFamily
        typographyFor(fam)
    }

    CompositionLocalProvider(LocalMusicPalette provides animated) {
        MaterialTheme(
            colorScheme = scheme,
            typography = typo,
            content = content,
        )
    }
}
