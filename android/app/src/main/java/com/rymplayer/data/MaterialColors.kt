package com.rymplayer.data

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * RyM Material: a whole Material 3 color scheme from one color (the user's pick, the wallpaper's
 * or the playing song's cover). Like Material's own tonal palettes, each role is a "tone" of a
 * palette: the same hue and colorfulness at a set lightness (CIELAB L*, the lightness Material's
 * tones use), so text keeps its contrast whatever color is picked. No Android in here (tested on
 * the JVM); the app turns [Roles] into Compose's ColorScheme.
 */
object MaterialColors {
    /** How colorful the scheme is: Material's "tonal spot", a livelier one, or greys only. */
    enum class Style { Tonal, Vibrant, Mono }

    /** The Material 3 roles, as ARGB. */
    data class Roles(
        val primary: Int, val onPrimary: Int, val primaryContainer: Int, val onPrimaryContainer: Int, val inversePrimary: Int,
        val secondary: Int, val onSecondary: Int, val secondaryContainer: Int, val onSecondaryContainer: Int,
        val tertiary: Int, val onTertiary: Int, val tertiaryContainer: Int, val onTertiaryContainer: Int,
        val error: Int, val onError: Int, val errorContainer: Int, val onErrorContainer: Int,
        val background: Int, val onBackground: Int, val surface: Int, val onSurface: Int,
        val surfaceVariant: Int, val onSurfaceVariant: Int, val surfaceTint: Int,
        val inverseSurface: Int, val inverseOnSurface: Int, val outline: Int, val outlineVariant: Int, val scrim: Int,
        val surfaceBright: Int, val surfaceDim: Int,
        val surfaceContainerLowest: Int, val surfaceContainerLow: Int, val surfaceContainer: Int,
        val surfaceContainerHigh: Int, val surfaceContainerHighest: Int,
    )

    /** Colors to pick from in the settings (Material's own baseline purple first). */
    val SWATCHES = listOf(
        0xFF6750A4.toInt(), 0xFF0061A4.toInt(), 0xFF006E1C.toInt(), 0xFF8B5000.toInt(), 0xFFB3261E.toInt(), 0xFF984061.toInt(),
        0xFF006A6A.toInt(), 0xFF7D5260.toInt(), 0xFF4355B9.toInt(), 0xFF6C5E00.toInt(), 0xFFFF5533.toInt(), 0xFF1ED760.toInt(),
    )

    /** A palette: one hue and colorfulness, any lightness. */
    class Palette(val hue: Double, val chroma: Double) {
        /** The color at lightness [tone] (0 black ... 100 white), as colorful as sRGB allows. */
        fun tone(tone: Int): Int = when {
            tone <= 0 -> BLACK
            tone >= 100 -> WHITE
            else -> lch(tone.toDouble(), chroma, hue)
        }
    }

    fun scheme(seed: Int, dark: Boolean, style: Style = Style.Tonal, black: Boolean = false): Roles {
        val (_, c, h) = toLch(seed)
        val p: Palette
        val s: Palette
        val t: Palette
        val n: Palette
        val nv: Palette
        when (style) {
            Style.Tonal -> {
                p = Palette(h, 42.0); s = Palette(h, 18.0); t = Palette(h + 60, 28.0); n = Palette(h, 5.0); nv = Palette(h, 9.0)
            }
            Style.Vibrant -> {
                p = Palette(h, c.coerceIn(56.0, 90.0)); s = Palette(h + 15, 32.0); t = Palette(h + 45, 44.0); n = Palette(h, 10.0); nv = Palette(h, 14.0)
            }
            Style.Mono -> {
                p = Palette(h, 0.0); s = Palette(h, 0.0); t = Palette(h, 0.0); n = Palette(h, 0.0); nv = Palette(h, 0.0)
            }
        }
        val e = Palette(38.0, 62.0)
        return if (dark) Roles(
            primary = p.tone(80), onPrimary = p.tone(20), primaryContainer = p.tone(30), onPrimaryContainer = p.tone(90), inversePrimary = p.tone(40),
            secondary = s.tone(80), onSecondary = s.tone(20), secondaryContainer = s.tone(30), onSecondaryContainer = s.tone(90),
            tertiary = t.tone(80), onTertiary = t.tone(20), tertiaryContainer = t.tone(30), onTertiaryContainer = t.tone(90),
            error = e.tone(80), onError = e.tone(20), errorContainer = e.tone(30), onErrorContainer = e.tone(90),
            background = if (black) BLACK else n.tone(6), onBackground = n.tone(90),
            surface = if (black) BLACK else n.tone(6), onSurface = n.tone(90),
            surfaceVariant = nv.tone(30), onSurfaceVariant = nv.tone(80), surfaceTint = p.tone(80),
            inverseSurface = n.tone(90), inverseOnSurface = n.tone(20), outline = nv.tone(60), outlineVariant = nv.tone(30), scrim = BLACK,
            surfaceBright = n.tone(if (black) 18 else 24), surfaceDim = if (black) BLACK else n.tone(6),
            surfaceContainerLowest = if (black) BLACK else n.tone(4), surfaceContainerLow = n.tone(if (black) 6 else 10),
            surfaceContainer = n.tone(if (black) 9 else 12), surfaceContainerHigh = n.tone(if (black) 13 else 17),
            surfaceContainerHighest = n.tone(if (black) 17 else 22),
        ) else Roles(
            primary = p.tone(40), onPrimary = WHITE, primaryContainer = p.tone(90), onPrimaryContainer = p.tone(10), inversePrimary = p.tone(80),
            secondary = s.tone(40), onSecondary = WHITE, secondaryContainer = s.tone(90), onSecondaryContainer = s.tone(10),
            tertiary = t.tone(40), onTertiary = WHITE, tertiaryContainer = t.tone(90), onTertiaryContainer = t.tone(10),
            error = e.tone(40), onError = WHITE, errorContainer = e.tone(90), onErrorContainer = e.tone(10),
            background = n.tone(98), onBackground = n.tone(10), surface = n.tone(98), onSurface = n.tone(10),
            surfaceVariant = nv.tone(90), onSurfaceVariant = nv.tone(30), surfaceTint = p.tone(40),
            inverseSurface = n.tone(20), inverseOnSurface = n.tone(95), outline = nv.tone(50), outlineVariant = nv.tone(80), scrim = BLACK,
            surfaceBright = n.tone(98), surfaceDim = n.tone(87),
            surfaceContainerLowest = WHITE, surfaceContainerLow = n.tone(96), surfaceContainer = n.tone(94),
            surfaceContainerHigh = n.tone(92), surfaceContainerHighest = n.tone(90),
        )
    }

    /** A color from a hue (0..360) and how colorful (0..1), for the picker's sliders. */
    fun fromHue(hue: Float, colorful: Float): Int = lch(55.0, 8.0 + colorful * 82.0, hue.toDouble())

    /** The hue (0..360) and colorfulness (0..1) of [argb], for the sliders. */
    fun hueOf(argb: Int): Pair<Float, Float> {
        val (_, c, h) = toLch(argb)
        return h.toFloat() to ((c - 8.0) / 82.0).coerceIn(0.0, 1.0).toFloat()
    }

    /** WCAG contrast ratio of two colors (1..21). */
    fun contrast(a: Int, b: Int): Double {
        val la = luminance(a)
        val lb = luminance(b)
        return (maxOf(la, lb) + 0.05) / (minOf(la, lb) + 0.05)
    }

    fun hex(argb: Int): String = "#%06X".format(argb and 0xFFFFFF)

    /** "#rrggbb" (or "rrggbb") as an opaque color; null when it isn't one. */
    fun parseHex(text: String): Int? {
        val t = text.trim().removePrefix("#")
        if (t.length != 6 || t.any { it.lowercaseChar() !in "0123456789abcdef" }) return null
        return (0xFF000000.toInt()) or t.toInt(16)
    }

    // ------------------------------------------------------------------ the color math (D65)

    private const val BLACK = 0xFF000000.toInt()
    private const val WHITE = 0xFFFFFFFF.toInt()

    private fun linear(c: Int): Double {
        val v = c / 255.0
        return if (v <= 0.04045) v / 12.92 else ((v + 0.055) / 1.055).pow(2.4)
    }

    private fun gamma(v: Double): Double = if (v <= 0.0031308) v * 12.92 else 1.055 * v.pow(1 / 2.4) - 0.055

    private fun luminance(argb: Int): Double =
        0.2126 * linear(argb shr 16 and 255) + 0.7152 * linear(argb shr 8 and 255) + 0.0722 * linear(argb and 255)

    private const val XN = 0.95047
    private const val YN = 1.0
    private const val ZN = 1.08883

    private fun f(t: Double) = if (t > 216.0 / 24389) cbrt(t) else (24389.0 / 27 * t + 16) / 116

    private fun fInv(t: Double) = if (t * t * t > 216.0 / 24389) t * t * t else (116 * t - 16) / (24389.0 / 27)

    /** L*, C*, h (degrees) of an sRGB color. */
    fun toLch(argb: Int): Triple<Double, Double, Double> {
        val r = linear(argb shr 16 and 255)
        val g = linear(argb shr 8 and 255)
        val b = linear(argb and 255)
        val x = (0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / XN
        val y = (0.2126729 * r + 0.7151522 * g + 0.0721750 * b) / YN
        val z = (0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / ZN
        val l = 116 * f(y) - 16
        val aa = 500 * (f(x) - f(y))
        val bb = 200 * (f(y) - f(z))
        val h = Math.toDegrees(atan2(bb, aa)).let { if (it < 0) it + 360 else it }
        return Triple(l, hypot(aa, bb), h)
    }

    /** The sRGB color at L*, C*, h, or null when sRGB can't show it. */
    private fun lchOrNull(l: Double, c: Double, h: Double): Int? {
        val hr = Math.toRadians(h)
        val aa = c * cos(hr)
        val bb = c * sin(hr)
        val fy = (l + 16) / 116
        val x = XN * fInv(fy + aa / 500)
        val y = YN * fInv(fy)
        val z = ZN * fInv(fy - bb / 200)
        val r = 3.2404542 * x - 1.5371385 * y - 0.4985314 * z
        val g = -0.9692660 * x + 1.8760108 * y + 0.0415560 * z
        val b = 0.0556434 * x - 0.2040259 * y + 1.0572252 * z
        val eps = 1e-4
        if (r < -eps || g < -eps || b < -eps || r > 1 + eps || g > 1 + eps || b > 1 + eps) return null
        fun ch(v: Double) = (gamma(v.coerceIn(0.0, 1.0)) * 255).roundToInt().coerceIn(0, 255)
        return (0xFF shl 24) or (ch(r) shl 16) or (ch(g) shl 8) or ch(b)
    }

    /** L*, C*, h as sRGB: the lightness and hue kept, the colorfulness lowered until it fits. */
    private fun lch(l: Double, c: Double, h: Double): Int {
        val hue = ((h % 360) + 360) % 360
        lchOrNull(l, c, hue)?.let { return it }
        var lo = 0.0
        var hi = c
        repeat(24) {
            val mid = (lo + hi) / 2
            if (lchOrNull(l, mid, hue) != null) lo = mid else hi = mid
        }
        return lchOrNull(l, lo, hue) ?: lchOrNull(l, 0.0, hue)!!
    }

    /** True when [a] and [b] differ by at most [by] in each channel (for tests). */
    fun near(a: Int, b: Int, by: Int = 2): Boolean =
        listOf(16, 8, 0).all { sh -> abs((a shr sh and 255) - (b shr sh and 255)) <= by }
}
