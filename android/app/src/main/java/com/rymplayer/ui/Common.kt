package com.rymplayer.ui

import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.composed
import androidx.compose.foundation.border
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import com.rymplayer.tr
import androidx.compose.material.icons.filled.PlayArrow

import androidx.compose.material3.ExperimentalMaterial3Api

import androidx.compose.material3.ModalBottomSheet

import android.content.Context
import android.content.Intent
import android.graphics.drawable.BitmapDrawable
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Album
import androidx.compose.material.icons.filled.Category
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.ThumbUp
import androidx.compose.material.icons.filled.ThumbDown
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Radio
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.palette.graphics.Palette
import coil.compose.SubcomposeAsyncImage
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import com.rymplayer.AppViewModel
import com.rymplayer.MenuFor
import com.rymplayer.Screen
import com.rymplayer.data.Track
import com.rymplayer.data.thumbSized

val Accent = Color(0xFFFF2D55)

/** The dimmer text's color: light grey, or RyM Material's own (it can be a light theme). */
var themeDim by androidx.compose.runtime.mutableStateOf(Color(0xFFAAAAAA))

/** The full player is open (always dark: the status bar's icons stay light over it). */
var fullPlayerUp by androidx.compose.runtime.mutableStateOf(false)

/** RyM Material is on (its cards take Material's surface colors). */
var themeMaterial by androidx.compose.runtime.mutableStateOf(false)
val Dim: Color get() = themeDim

/** RyM Material's settings, for [RymTheme]: where the color comes from ("wallpaper", "cover",
 *  "color"), the picked color, "system"/"dark"/"light", the style, pure black, and the cover. */
data class MaterialLook(
    val source: String,
    val seed: Int,
    val mode: String,
    val style: com.rymplayer.data.MaterialColors.Style,
    val black: Boolean,
    val coverUrl: String?,
)

private fun com.rymplayer.data.MaterialColors.Roles.scheme(dark: Boolean): androidx.compose.material3.ColorScheme {
    fun c(v: Int) = Color(v)
    return if (dark) darkColorScheme(
        primary = c(primary), onPrimary = c(onPrimary), primaryContainer = c(primaryContainer), onPrimaryContainer = c(onPrimaryContainer), inversePrimary = c(inversePrimary),
        secondary = c(secondary), onSecondary = c(onSecondary), secondaryContainer = c(secondaryContainer), onSecondaryContainer = c(onSecondaryContainer),
        tertiary = c(tertiary), onTertiary = c(onTertiary), tertiaryContainer = c(tertiaryContainer), onTertiaryContainer = c(onTertiaryContainer),
        background = c(background), onBackground = c(onBackground), surface = c(surface), onSurface = c(onSurface),
        surfaceVariant = c(surfaceVariant), onSurfaceVariant = c(onSurfaceVariant), surfaceTint = c(surfaceTint),
        inverseSurface = c(inverseSurface), inverseOnSurface = c(inverseOnSurface),
        error = c(error), onError = c(onError), errorContainer = c(errorContainer), onErrorContainer = c(onErrorContainer),
        outline = c(outline), outlineVariant = c(outlineVariant), scrim = c(scrim),
        surfaceBright = c(surfaceBright), surfaceDim = c(surfaceDim), surfaceContainer = c(surfaceContainer),
        surfaceContainerHigh = c(surfaceContainerHigh), surfaceContainerHighest = c(surfaceContainerHighest),
        surfaceContainerLow = c(surfaceContainerLow), surfaceContainerLowest = c(surfaceContainerLowest),
    ) else androidx.compose.material3.lightColorScheme(
        primary = c(primary), onPrimary = c(onPrimary), primaryContainer = c(primaryContainer), onPrimaryContainer = c(onPrimaryContainer), inversePrimary = c(inversePrimary),
        secondary = c(secondary), onSecondary = c(onSecondary), secondaryContainer = c(secondaryContainer), onSecondaryContainer = c(onSecondaryContainer),
        tertiary = c(tertiary), onTertiary = c(onTertiary), tertiaryContainer = c(tertiaryContainer), onTertiaryContainer = c(onTertiaryContainer),
        background = c(background), onBackground = c(onBackground), surface = c(surface), onSurface = c(onSurface),
        surfaceVariant = c(surfaceVariant), onSurfaceVariant = c(onSurfaceVariant), surfaceTint = c(surfaceTint),
        inverseSurface = c(inverseSurface), inverseOnSurface = c(inverseOnSurface),
        error = c(error), onError = c(onError), errorContainer = c(errorContainer), onErrorContainer = c(onErrorContainer),
        outline = c(outline), outlineVariant = c(outlineVariant), scrim = c(scrim),
        surfaceBright = c(surfaceBright), surfaceDim = c(surfaceDim), surfaceContainer = c(surfaceContainer),
        surfaceContainerHigh = c(surfaceContainerHigh), surfaceContainerHighest = c(surfaceContainerHighest),
        surfaceContainerLow = c(surfaceContainerLow), surfaceContainerLowest = c(surfaceContainerLowest),
    )
}

/** RyM Material's scheme: the wallpaper's (Android 12+), the cover's or the picked color's. */
@Composable
internal fun materialScheme(m: MaterialLook): Pair<androidx.compose.material3.ColorScheme, Boolean> {
    val dark = when (m.mode) { "dark" -> true; "light" -> false; else -> androidx.compose.foundation.isSystemInDarkTheme() }
    val context = LocalContext.current
    // The cover's color is always worked out (so switching to it is instant); used when chosen.
    val cover = coverColor(m.coverUrl.takeIf { m.source == "cover" })
    val scheme = if (m.source == "wallpaper" && android.os.Build.VERSION.SDK_INT >= 31) {
        val s = if (dark) androidx.compose.material3.dynamicDarkColorScheme(context) else androidx.compose.material3.dynamicLightColorScheme(context)
        if (dark && m.black) s.copy(background = Color.Black, surface = Color.Black, surfaceDim = Color.Black, surfaceContainerLowest = Color.Black) else s
    } else {
        val seed = if (m.source == "cover" && m.coverUrl != null) cover.toArgb() else m.seed
        remember(seed, dark, m.style, m.black) { com.rymplayer.data.MaterialColors.scheme(seed, dark, m.style, m.black && dark).scheme(dark) }
    }
    return scheme to dark
}

/** The color theme's background (Settings > Colors); null: the app's own. */
var themeBg by androidx.compose.runtime.mutableStateOf<Color?>(null)

/** Cyber HUD: corners cut at 45 degrees instead of rounded. */
var themeCut by androidx.compose.runtime.mutableStateOf(false)

/** A theme's corner: cut at 45 degrees on Cyber HUD, rounded otherwise. */
fun themeShape(corner: Dp): androidx.compose.ui.graphics.Shape =
    if (themeCut) androidx.compose.foundation.shape.CutCornerShape(corner.coerceAtLeast(8.dp)) else RoundedCornerShape(corner)

/** The pages' background: the color theme's, else near black, or pure black in RyM YTM. */
fun pageColor(ytm: Boolean) = themeBg ?: if (ytm) Color.Black else Color(0xFF0B0B0D)

private fun hex(h: String) = Color(com.rymplayer.data.Themes.argb(h) ?: 0xFF808080.toInt())

/** The theme's pattern (grid, dots, rain...) as a small picture repeated over the app; null: plain. */
private fun patternBrush(t: com.rymplayer.data.Themes.Theme, s: Float): androidx.compose.ui.graphics.ShaderBrush? {
    val text = com.rymplayer.data.Themes.argb(t.text) ?: return null
    val acc = com.rymplayer.data.Themes.argb(t.accent2) ?: return null
    fun a(c: Int, alpha: Int) = (c and 0xFFFFFF) or (alpha shl 24)
    val (w, h) = when (t.style) {
        "grid" -> 40 to 40; "dots" -> 12 to 12; "halftone" -> 14 to 14; "rain" -> 60 to 120; "scanlines" -> 4 to 4
        "hud" -> 64 to 64; "aqua" -> 120 to 120; "stars" -> 160 to 160; "ash" -> 150 to 150; else -> return null
    }
    val bmp = android.graphics.Bitmap.createBitmap((w * s).toInt().coerceAtLeast(1), (h * s).toInt().coerceAtLeast(1), android.graphics.Bitmap.Config.ARGB_8888)
    val c = android.graphics.Canvas(bmp)
    val p = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply { strokeWidth = s }
    val rnd = java.util.Random(7)
    val (W, H) = w * s to h * s
    when (t.style) {
        "grid" -> { p.color = a(text, 30); c.drawLine(0f, H - s / 2, W, H - s / 2, p); c.drawLine(W - s / 2, 0f, W - s / 2, H, p) }
        "dots" -> { p.color = a(text, 36); c.drawCircle(6 * s, 6 * s, 1.6f * s, p) }
        "halftone" -> { p.color = a(0, 42); c.drawCircle(7 * s, 7 * s, 3.2f * s, p) }
        "scanlines" -> { p.color = a(0, 60); c.drawRect(0f, 0f, W, s, p) }
        "rain" -> { p.color = a(acc, 60); repeat(7) { val x = rnd.nextInt(w) * s; val y = rnd.nextInt(h) * s; c.drawLine(x, y, x, y + (10 + rnd.nextInt(18)) * s, p) } }
        "hud" -> {
            p.color = a(acc, 80); val k = 6 * s
            c.drawLine(0f, 0f, k, 0f, p); c.drawLine(0f, 0f, 0f, k, p); c.drawLine(W, 0f, W - k, 0f, p); c.drawLine(W - s / 2, 0f, W - s / 2, k, p)
            c.drawLine(0f, H - s / 2, k, H - s / 2, p); c.drawLine(0f, H, 0f, H - k, p); c.drawLine(W, H - s / 2, W - k, H - s / 2, p); c.drawLine(W - s / 2, H, W - s / 2, H - k, p)
        }
        "aqua" -> { p.style = android.graphics.Paint.Style.STROKE; p.color = a(-1, 80); repeat(5) { c.drawCircle(rnd.nextInt(w) * s, rnd.nextInt(h) * s, (3 + rnd.nextInt(9)) * s, p) } }
        "ash" -> repeat(16) { p.color = a(text, 35 + rnd.nextInt(55)); c.drawCircle(rnd.nextInt(w) * s, rnd.nextInt(h) * s, (0.7f + rnd.nextInt(10) / 8f) * s, p) }
        "stars" -> repeat(26) { p.color = a(if (rnd.nextInt(4) == 0) acc else text, 50 + rnd.nextInt(150)); c.drawCircle(rnd.nextInt(w) * s, rnd.nextInt(h) * s, 0.8f * s, p) }
    }
    return androidx.compose.ui.graphics.ShaderBrush(androidx.compose.ui.graphics.ImageShader(bmp.asImageBitmap(), androidx.compose.ui.graphics.TileMode.Repeated, androidx.compose.ui.graphics.TileMode.Repeated))
}

@Composable
fun RymTheme(ytm: Boolean = false, colors: com.rymplayer.data.Themes.Theme? = null, noir: Boolean = false, material: MaterialLook? = null, content: @Composable () -> Unit) {
    val m3 = material?.let { materialScheme(it) }
    // RyM Material: the pages, the dim text and the status bar's icons follow its (maybe light) scheme.
    themeDim = m3?.first?.onSurfaceVariant ?: Color(0xFFAAAAAA)
    val view = androidx.compose.ui.platform.LocalView.current
    val playerUp = fullPlayerUp
    androidx.compose.runtime.SideEffect {
        themeBg = m3?.first?.background ?: colors?.let { hex(it.bg) }
        themeCut = m3 == null && colors?.cut == true
        themeMaterial = m3 != null
        val window = (view.context as? android.app.Activity)?.window
        if (window != null && !view.isInEditMode) {
            val bars = androidx.core.view.WindowCompat.getInsetsController(window, view)
            val light = m3 != null && !m3.second && !playerUp
            bars.isAppearanceLightStatusBars = light
            bars.isAppearanceLightNavigationBars = light
        }
    }
    val scheme = if (m3 != null) m3.first else if (colors == null && noir) darkColorScheme(
        // RyM Noir (the PC's colors): #121212 pages, #202020 tiles, grey words, green.
        primary = NoirGreen,
        onPrimary = Color.Black,
        background = Color(0xFF121212),
        surface = Color(0xFF121212),
        surfaceVariant = Color(0xFF202020),
        onSurfaceVariant = Color(0xFF898989),
        onBackground = Color(0xFFE0E0E0),
        onSurface = Color(0xFFE0E0E0),
    ) else if (colors == null) darkColorScheme(
        primary = if (ytm) Color(0xFFFF3048) else Accent,
        background = if (ytm) Color.Black else Color(0xFF0B0B0D),
        surface = if (ytm) Color.Black else Color(0xFF0B0B0D),
        surfaceVariant = if (ytm) Color(0xFF212121) else Color(0xFF1C1C21),
        onSurfaceVariant = Dim,
        // Pure white text on the dark pages (the default is a light grey).
        onBackground = Color.White,
        onSurface = Color.White,
    ) else if (colors.dark) darkColorScheme(
        primary = hex(colors.accent), secondary = hex(colors.accent2), onPrimary = hex(colors.bg),
        background = hex(colors.bg), surface = hex(colors.bg), surfaceVariant = hex(colors.raised),
        onSurfaceVariant = hex(colors.dim), onBackground = hex(colors.text), onSurface = hex(colors.text), outline = hex(colors.border),
    ) else androidx.compose.material3.lightColorScheme(
        primary = hex(colors.accent), secondary = hex(colors.accent2), onPrimary = hex(colors.bg),
        background = hex(colors.bg), surface = hex(colors.bg), surfaceVariant = hex(colors.raised),
        onSurfaceVariant = hex(colors.dim), onBackground = hex(colors.text), onSurface = hex(colors.text), outline = hex(colors.border),
    )
    val density = androidx.compose.ui.platform.LocalDensity.current.density
    val brush = remember(colors, density, m3 != null) { colors?.takeIf { m3 == null }?.let { patternBrush(it, density) } }
    // RyM Material: Material 3's rounder corners.
    val shapes = if (m3 != null) androidx.compose.material3.Shapes(
        extraSmall = RoundedCornerShape(8.dp), small = RoundedCornerShape(12.dp), medium = RoundedCornerShape(16.dp),
        large = RoundedCornerShape(24.dp), extraLarge = RoundedCornerShape(32.dp),
    ) else MaterialTheme.shapes
    MaterialTheme(colorScheme = scheme, shapes = shapes) {
        val vignette = m3 == null && colors?.vignette == true
        Box(Modifier.fillMaxSize().drawWithContent {
            drawContent()
            brush?.let { drawRect(it) }
            if (vignette && size.minDimension > 1f) {
                drawRect(androidx.compose.ui.graphics.Brush.radialGradient(0.45f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.6f), center = center, radius = size.maxDimension * 0.62f))
            }
        }) { content() }
    }
}

/** RyM Noir's green. */
val NoirGreen = Color(0xFF1ED760)

/** Cover art with a rounded corner and a note placeholder while it loads. */
@Composable
fun Cover(url: String?, size: Dp, px: Int, corner: Dp = 8.dp, modifier: Modifier = Modifier, muted: Boolean = false) {
    val shape = if (themeCut && corner > 0.dp) androidx.compose.foundation.shape.CutCornerShape(size * 0.12f) else RoundedCornerShape(corner)
    SubcomposeAsyncImage(
        model = ImageRequest.Builder(LocalContext.current).data(thumbSized(url, px)).crossfade(250).build(),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        // Remorse: the cover keeps 30% of its color.
        colorFilter = if (muted) androidx.compose.ui.graphics.ColorFilter.colorMatrix(androidx.compose.ui.graphics.ColorMatrix().apply { setToSaturation(0.3f) }) else null,
        modifier = modifier.size(size).clip(shape),
        loading = { Placeholder(size, shape) },
        error = { Placeholder(size, shape) },
    )
}

@Composable
private fun Placeholder(size: Dp, shape: androidx.compose.ui.graphics.Shape) {
    Box(Modifier.size(size).clip(shape).background(Color(0xFF26262C)), contentAlignment = Alignment.Center) {
        Icon(Icons.Default.MusicNote, null, tint = Dim, modifier = Modifier.size(size * 0.4f))
    }
}

/** The cover's most colorful shade, darkened for a background; fades when the song changes. */
@Composable
fun coverColor(url: String?): Color {
    val context = LocalContext.current
    var target by remember { mutableStateOf(url?.let { CoverColors.get(it) }?.let { Color(it) } ?: Color(0xFF2A2A30)) }
    LaunchedEffect(url) {
        if (url == null) return@LaunchedEffect
        CoverColors.get(url)?.let { target = Color(it); return@LaunchedEffect }
        val req = ImageRequest.Builder(context).data(thumbSized(url, 96)).allowHardware(false).build()
        val bmp = ((context.imageLoader.execute(req) as? SuccessResult)?.drawable as? BitmapDrawable)?.bitmap ?: return@LaunchedEffect
        val p = Palette.from(bmp).generate()
        val rgb = (p.vibrantSwatch ?: p.mutedSwatch ?: p.dominantSwatch)?.rgb ?: return@LaunchedEffect
        CoverColors.put(url, rgb)
        target = Color(rgb)
    }
    return animateColorAsState(target, tween(900), label = "cover").value
}

/** Covers' colours already worked out (Palette runs once per cover). */
private val CoverColors = android.util.LruCache<String, Int>(128)

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun SongRow(vm: AppViewModel, t: Track, current: Boolean, onClick: () -> Unit, queueIndex: Int? = null, menuOnHold: Boolean = true, why: String = "", preview: Boolean = false) {
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(onClick = onClick, onLongClick = if (menuOnHold) ({ vm.menu = MenuFor(t, queueIndex) }) else null)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(t.thumb, 50.dp, 120, 6.dp)
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(
                t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold,
                color = if (current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onBackground,
            )
            // The artist's name opens their page; album and length follow it.
            Row {
                if (t.artist.isNotBlank()) {
                    Text(
                        t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Dim, fontSize = 13.sp,
                        modifier = Modifier.weight(1f, fill = false).clickable(enabled = t.link == null && com.rymplayer.data.isYouTube(t.videoId)) { vm.goArtist(t) },
                    )
                }
                // Why RyM picked it for Up next.
                if (why.isNotEmpty()) Text(" • $why", maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.primary.copy(alpha = 0.85f), fontSize = 13.sp)
                val rest = listOf(t.album, t.duration).filter { it.isNotBlank() }.joinToString(" • ")
                if (rest.isNotEmpty() && why.isEmpty()) Text((if (t.artist.isNotBlank()) " • " else "") + rest, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Dim, fontSize = 13.sp)
            }
        }
        if (t.videoId in vm.liked) Icon(Icons.Default.Favorite, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(16.dp))
        // "Preview Drop": 15 seconds from the song's best part, before adding it.
        if (preview && t.link == null && com.rymplayer.data.isYouTube(t.videoId)) {
            val on = vm.player.previewing == t.videoId
            IconButton(onClick = { vm.player.preview(t) }) {
                Icon(if (on) Icons.Default.Stop else Icons.Default.Headphones, tr("Preview"), tint = if (on) MaterialTheme.colorScheme.primary else Dim)
            }
        }
        IconButton(onClick = { vm.menu = MenuFor(t, queueIndex) }) { Icon(Icons.Default.MoreVert, tr("More"), tint = Dim) }
    }
}

/**
 * The song menu: one sheet from the bottom of the screen for the whole app (rows open it with ⋮ or
 * a long-press, the player with its ⋮). A single shared sheet can't get stuck the way a small
 * menu attached to each row of a scrolling list did.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SongSheet(vm: AppViewModel, m: MenuFor, onDismiss: () -> Unit) {
    val t = m.track
    val queueIndex = m.queueIndex
    val context = LocalContext.current
    var pick by remember(t.videoId) { mutableStateOf(false) }
    var kinds by remember(t.videoId) { mutableStateOf(false) }
    var askDownload by remember(t.videoId) { mutableStateOf(false) }
    if (pick) {
        SaveToPlaylist(vm, t) { pick = false; onDismiss() }
        return
    }
    // "Download": what to download, and only that.
    if (askDownload) {
        val video = vm.hasVideo && com.rymplayer.data.isYouTube(t.videoId)
        // The song's link is looked up while the choice is read, so the download starts at once.
        LaunchedEffect(t.videoId) { if (com.rymplayer.data.isYouTube(t.videoId)) com.rymplayer.playback.Streams.prefetchLink(t.videoId) }
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { askDownload = false; onDismiss() },
            title = { Text(tr("What to download?")) },
            text = {
                Column {
                    val choice = @Composable { label: String, go: () -> Unit ->
                        Text(label, fontSize = 16.sp, modifier = Modifier.fillMaxWidth().clickable { askDownload = false; onDismiss(); go() }.padding(vertical = 14.dp))
                    }
                    choice(tr("Song (fast, about 160 kbps)")) { vm.download(t, best = false) }
                    choice(tr("Song (best quality)")) { vm.download(t, best = true) }
                    if (video) {
                        choice(tr("Video (720p)")) { vm.downloadLink("https://www.youtube.com/watch?v=${t.videoId}", true, 720) }
                        choice(tr("Video (1080p)")) { vm.downloadLink("https://www.youtube.com/watch?v=${t.videoId}", true, 1080) }
                    }
                }
            },
            confirmButton = {},
            dismissButton = { androidx.compose.material3.TextButton({ askDownload = false; onDismiss() }) { Text(tr("Cancel")) } },
        )
        return
    }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = AppColorsSheet, contentColor = MaterialTheme.colorScheme.onBackground) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(t.thumb, 48.dp, 120, 6.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onBackground)
                Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Dim, fontSize = 13.sp)
            }
        }
        Spacer(Modifier.height(8.dp))
        fun item(label: String, icon: ImageVector, action: () -> Unit) = @Composable {
            Row(
                Modifier.fillMaxWidth().clickable { onDismiss(); action() }.padding(horizontal = 20.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(icon, null, tint = Dim)
                Spacer(Modifier.width(20.dp))
                Text(label, fontSize = 15.sp, color = MaterialTheme.colorScheme.onBackground)
            }
        }
        item(tr("Start radio"), Icons.Default.Radio) { vm.playRadio(t) }()
        item(tr("Play next"), Icons.Default.SkipNext) { vm.player.playNext(t) }()
        item(tr("Add to queue"), Icons.AutoMirrored.Filled.QueueMusic) { vm.player.addToQueue(t) }()
        item(tr("Why this song?"), Icons.Default.Info) { vm.why(t) }()
        item(tr("Recommend more"), Icons.Default.ThumbUp) { vm.recommendMore(t) }()
        item(tr("Don't recommend"), Icons.Default.ThumbDown) { vm.dontRecommend(t) }()
        // RaM points: the artist's kind, put right by hand.
        Row(
            Modifier.fillMaxWidth().clickable { kinds = !kinds }.padding(horizontal = 20.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Default.Category, null, tint = Dim)
            Spacer(Modifier.width(20.dp))
            Text(tr("This artist's kind"), fontSize = 15.sp, color = MaterialTheme.colorScheme.onBackground)
        }
        if (kinds) {
            for (k in com.rymplayer.data.RamPoints.Kind.entries) {
                Text(
                    tr(k.title),
                    fontSize = 15.sp,
                    color = MaterialTheme.colorScheme.onBackground,
                    modifier = Modifier.fillMaxWidth().clickable { onDismiss(); vm.setArtistKind(t, k) }.padding(start = 64.dp, top = 10.dp, bottom = 10.dp),
                )
            }
        }
        if (com.rymplayer.data.LocalSongs.isLocal(t.videoId)) item(tr("Download"), Icons.Default.Download) { vm.download(t) }()
        else Row(
            Modifier.fillMaxWidth().clickable { askDownload = true }.padding(horizontal = 20.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Default.Download, null, tint = Dim)
            Spacer(Modifier.width(20.dp))
            Text(tr("Download"), fontSize = 15.sp, color = MaterialTheme.colorScheme.onBackground)
        }
        if (com.rymplayer.playback.Vlc.installed(LocalContext.current) && com.rymplayer.data.isYouTube(t.videoId)) {
            item(tr("Open in VLC"), Icons.Default.PlayArrow) { vm.openInVlc(t) }()
        }
        val youtube = com.rymplayer.data.isYouTube(t.videoId)
        if (vm.api.signedIn && youtube) {
            val liked = t.videoId in vm.liked
            item(if (liked) tr("Remove from liked songs") else tr("Add to liked songs"), if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder) { vm.toggleLike(t) }()
            Row(
                Modifier.fillMaxWidth().clickable { pick = true }.padding(horizontal = 20.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.AutoMirrored.Filled.PlaylistAdd, null, tint = Dim)
                Spacer(Modifier.width(20.dp))
                Text(tr("Save to playlist"), fontSize = 15.sp, color = MaterialTheme.colorScheme.onBackground)
            }
        }
        t.albumId?.let { id -> item(tr("Go to album"), Icons.Default.Album) { vm.open(Screen.Songs(Screen.Kind.Album, id, t.album)) }() }
        if (t.artist.isNotBlank() && youtube) item(tr("Go to artist"), Icons.Default.Person) { vm.goArtist(t) }()
        item(tr("Share"), Icons.Default.Share) { shareSong(context, t) }()
        if (vm.hasVideo && youtube) {
            item(tr("Watch video"), Icons.Default.PlayArrow) { vm.watchVideo(t) }()
        }
        if (queueIndex != null && queueIndex != vm.player.index) {
            item(tr("Remove from queue"), Icons.Default.MoreVert) { vm.player.take(queueIndex, tr("Removed from the queue")) }()
        }
        Spacer(Modifier.height(24.dp))
    }
}

/** Shares the song's link (with its name) through the phone's share sheet. */
fun shareSong(context: Context, t: Track) {
    // A file on this phone: a link to it opens nothing anywhere else.
    if (com.rymplayer.data.LocalSongs.isLocal(t.videoId)) {
        android.widget.Toast.makeText(context, tr("This song is already on your device"), android.widget.Toast.LENGTH_SHORT).show()
        return
    }
    // RyM's own page: it opens the song in RyM (YouTube Music without it). See docs/play/.
    val name = java.net.URLEncoder.encode(if (t.artist.isBlank()) t.title else "${t.title} - ${t.artist}", "UTF-8")
    val link = if (com.rymplayer.data.SoundCloud.isSoundCloud(t.videoId)) com.rymplayer.data.SoundCloud.shareLink(t.videoId) else "${com.rymplayer.data.YouTubeLinks.PLAY_PAGE}?v=${t.videoId}&t=$name"
    val text = "${t.title} - ${t.artist}\n$link"
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text).putExtra(Intent.EXTRA_TITLE, t.title)
    context.startActivity(Intent.createChooser(send, tr("Share")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/** A sheet a little lighter than the page, so it stands out (frosted see-through under Liquid Glass). */
internal val AppColorsSheet: Color
    @Composable get() = if (liquidMode > 0) Color(0xFF14141C).copy(alpha = 0.78f + (1 - liquidK) * 0.15f)
        else if (themeBg == null) androidx.compose.ui.graphics.lerp(Color(0xFF0B0B0D), Color.White, 0.08f) else MaterialTheme.colorScheme.surfaceVariant

// ---------------------------------------------------------------- Liquid Glass

/** Liquid Glass: 0 off, 1 half the app (the bars, the mini player, the menus, the player's
 *  controls; the lists stay solid and smooth), 2 full (the cards and lists too). */
var liquidMode by androidx.compose.runtime.mutableStateOf(0)

/** Its strength, 0.3 to 1. */
var liquidK by androidx.compose.runtime.mutableStateOf(0.6f)

/** A real blur (RenderEffect) on Android 12 and newer, not on battery saver or low battery (the
 *  same rule as the animations); otherwise a light frosted gradient, no blur at all. */
val liquidBlur: Boolean get() = android.os.Build.VERSION.SDK_INT >= 31 && !animPaused

/** Behind the glass: the playing cover, blurred (or its color as a gradient), and a scrim so the
 *  words stay clear on bright covers. A cached layer: it redraws only when the cover changes. */
@Composable
fun LiquidBackdrop(url: String?, tint: Color) {
    // A light RyM Material scheme gets a light backdrop (its own background over the cover), so
    // its dark words stay clear; every other theme, a dark one.
    val page = MaterialTheme.colorScheme.background
    val light = themeMaterial && page.luminance() > 0.5f
    val base = if (light) page else Color(0xFF0B0B0D)
    Box(Modifier.fillMaxSize().background(base)) {
        if (liquidBlur && url != null) {
            coil.compose.AsyncImage(
                model = thumbSized(url, 240), contentDescription = null,
                contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                modifier = Modifier.fillMaxSize().graphicsLayer { alpha = 0.95f }.blur(56.dp),
            )
        } else {
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(tint, androidx.compose.ui.graphics.lerp(tint, base, 0.85f)))))
        }
        Box(Modifier.fillMaxSize().background(if (light) page.copy(alpha = 0.55f + (1 - liquidK) * 0.2f) else Color.Black.copy(alpha = 0.30f + (1 - liquidK) * 0.25f)))
    }
}

/** The glass's rim: lit along the top-left, shaded toward the bottom-right. */
private val glassRim = Brush.linearGradient(
    0f to Color.White.copy(alpha = 0.45f), 0.38f to Color.White.copy(alpha = 0.08f), 0.62f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.40f),
)

/** A Liquid Glass surface: a see-through fill tinted [tint], a soft top-left sheen under the
 *  content, and a 1 dp lit rim. Light enough for scrolling (no blur of its own). A touch lights
 *  it: a soft light under the finger (tinted by the cover) that follows it and spreads, and the rim brightens. */
fun Modifier.liquidGlass(shape: androidx.compose.ui.graphics.Shape = androidx.compose.ui.graphics.RectangleShape, tint: Color = Color(0xFF14141C)): Modifier = composed {
    val k = liquidK
    var at by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    var down by remember { mutableStateOf(false) }
    val glow by androidx.compose.animation.core.animateFloatAsState(if (down) 1f else 0f, tween(if (down) 140 else 420), label = "glass")
    // A floating rounded piece gives a little under the finger; a full-width bar doesn't shrink.
    val squish = if (shape == androidx.compose.ui.graphics.RectangleShape) 1f else 1f - 0.03f * glow
    this.graphicsLayer { scaleX = squish; scaleY = squish }
        .clip(shape)
        .background(tint.copy(alpha = 0.18f + k * 0.30f), shape)
        // Watches the touches before the buttons inside get them, without taking them.
        .pointerInput(Unit) {
            awaitEachGesture {
                val first = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                at = first.position
                down = true
                while (true) {
                    val e = awaitPointerEvent(PointerEventPass.Initial)
                    val c = e.changes.firstOrNull { it.id == first.id } ?: break
                    if (!c.pressed) break
                    at = c.position
                }
                down = false
            }
        }
        .drawBehind {
            drawRect(Brush.linearGradient(listOf(Color.White.copy(alpha = 0.10f + k * 0.08f), Color.White.copy(alpha = 0.02f), Color.Transparent), start = androidx.compose.ui.geometry.Offset.Zero, end = androidx.compose.ui.geometry.Offset(size.width * 0.6f, size.height)))
            if (glow > 0f) {
                val r = 150.dp.toPx() * (0.6f + 0.4f * glow)
                drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = 0.26f * glow), androidx.compose.ui.graphics.lerp(tint, Color.White, 0.55f).copy(alpha = 0.12f * glow), Color.Transparent), center = at, radius = r), r, at)
            }
        }
        .border(1.dp, glassRim, shape)
        .border(1.dp, Color.White.copy(alpha = 0.40f * glow), shape)
}

@Composable
fun SaveToPlaylist(vm: AppViewModel, t: Track, onDismiss: () -> Unit) {
    var naming by remember { mutableStateOf(false) }
    if (naming) {
        NewPlaylist(onDismiss = onDismiss) { name -> vm.createPlaylist(name, t); onDismiss() }
        return
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(tr("Save to playlist")) },
        text = {
            LazyColumn(Modifier.heightIn(max = 380.dp)) {
                item {
                    Row(Modifier.fillMaxWidth().clickable { naming = true }.padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.AutoMirrored.Filled.PlaylistAdd, null)
                        Spacer(Modifier.width(14.dp))
                        Text(tr("New playlist"), fontWeight = FontWeight.SemiBold)
                    }
                }
                items(vm.playlists) { p ->
                    Row(Modifier.fillMaxWidth().clickable { vm.addToPlaylist(p, t); onDismiss() }.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(p.thumb, 40.dp, 120, 4.dp)
                        Spacer(Modifier.width(14.dp))
                        Text(p.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        },
        confirmButton = { TextButton(onDismiss) { Text(tr("Close")) } },
    )
}

@Composable
fun NewPlaylist(onDismiss: () -> Unit, onCreate: (String) -> Unit) {
    var name by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(tr("New playlist")) },
        text = { OutlinedTextField(name, { name = it }, label = { Text(tr("Title")) }, singleLine = true) },
        confirmButton = { TextButton({ if (name.isNotBlank()) onCreate(name.trim()) }) { Text(tr("Create")) } },
        dismissButton = { TextButton(onDismiss) { Text(tr("Cancel")) } },
    )
}

@Composable
fun Marquee(text: String, size: Int, weight: FontWeight, color: Color) {
    Text(text, maxLines = 1, fontSize = size.sp, fontWeight = weight, color = color, modifier = Modifier.basicMarquee())
}

val CardGap = Arrangement.spacedBy(12.dp)

/**
 * A page over the others (the player, Settings): its empty spots take the touch, so a tap there
 * can't reach what's behind it (a tab switched, the mini player paused).
 */
fun androidx.compose.ui.Modifier.takesAllTouches(): androidx.compose.ui.Modifier = this.then(
    androidx.compose.ui.Modifier.pointerInput(Unit) {
        // Being here is enough: only the top layer that's hit gets a touch, so it never reaches
        // the screen behind. Nothing is consumed (consuming every move stopped scrolling and the
        // sliders inside: Settings, the player's lyrics and seek bar).
        awaitPointerEventScope {
            while (true) awaitPointerEvent()
        }
    },
)
