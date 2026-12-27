package com.rymplayer.ui

import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.widthIn
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.runtime.derivedStateOf
import com.rymplayer.data.lyricAlpha
import com.rymplayer.data.lyricBlur
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.material3.TextButton
import androidx.compose.ui.graphics.toArgb
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.text.withStyle
import com.rymplayer.tr
import com.rymplayer.Ltr
import com.rymplayer.countOf
import com.rymplayer.fmt
import com.rymplayer.fmt
import androidx.compose.animation.AnimatedContent
import kotlin.math.roundToInt
import androidx.compose.material.icons.filled.Subtitles
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.Speed
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChangeIgnoreConsumed
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.zIndex
import androidx.compose.foundation.lazy.LazyListLayoutInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.foundation.border
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.OndemandVideo
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.filled.Translate
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rymplayer.AppViewModel
import com.rymplayer.data.Lrclib
import com.rymplayer.data.fmtTime

/**
 * The mini player's gestures: a tap or a swipe up opens the player, a swipe left or right skips
 * (next or previous, mirrored in Arabic), a long press likes or unlikes the song with a pulse.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun Modifier.miniGestures(vm: AppViewModel, t: com.rymplayer.data.Track): Modifier {
    val pulse = remember { androidx.compose.animation.core.Animatable(1f) }
    val slide = remember { androidx.compose.animation.core.Animatable(0f) }
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    val haptic = androidx.compose.ui.platform.LocalHapticFeedback.current
    val rtl = androidx.compose.ui.platform.LocalLayoutDirection.current == androidx.compose.ui.unit.LayoutDirection.Rtl
    val density = androidx.compose.ui.platform.LocalDensity.current
    val skipAt = with(density) { 72.dp.toPx() }
    val upAt = with(density) { 48.dp.toPx() }
    return this
        .graphicsLayer { translationX = slide.value; scaleX = pulse.value; scaleY = pulse.value }
        .pointerInput(t.videoId) {
            var dx = 0f
            var dy = 0f
            detectDragGestures(
                onDragStart = { dx = 0f; dy = 0f },
                onDragEnd = {
                    val sideways = kotlin.math.abs(dx) > kotlin.math.abs(dy)
                    when {
                        sideways && kotlin.math.abs(dx) > skipAt -> if ((dx < 0f) != rtl) vm.player.next() else vm.player.prev()
                        !sideways && dy < -upAt -> vm.playerOpen = true
                    }
                    scope.launch { slide.animateTo(0f) }
                },
                onDragCancel = { scope.launch { slide.animateTo(0f) } },
            ) { change, amount ->
                change.consume()
                dx += amount.x
                dy += amount.y
                // The bar follows the finger a little sideways, then springs back.
                scope.launch { slide.snapTo(dx * 0.35f) }
            }
        }
        .combinedClickable(
            onClick = { vm.playerOpen = true },
            onLongClick = {
                haptic.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
                vm.toggleLike(t)
                scope.launch {
                    pulse.animateTo(1.06f, androidx.compose.animation.core.tween(110))
                    pulse.animateTo(1f, androidx.compose.animation.core.spring(dampingRatio = 0.35f))
                }
            },
        )
}

@Composable
fun MiniPlayer(vm: AppViewModel, tint: Color) {
    val p = vm.player
    val t = p.current ?: return
    if (vm.noirTheme && vm.colors == null) {
        // RyM Noir: a rounded bar floating over the page, lighter while playing, a thin line under it.
        val bg by androidx.compose.animation.animateColorAsState(if (p.playing) Color(0xFF333842) else Color(0xFF202020), label = "bar")
        Column(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp).clip(RoundedCornerShape(10.dp)).background(bg).miniGestures(vm, t)) {
            Row(Modifier.padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(t.thumb, 44.dp, 120, 3.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Marquee(t.title, 15, FontWeight.Normal, Color(0xFFE0E0E0))
                    Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Color(0xFF898989), fontSize = 13.sp)
                }
                PlayPause(vm, 30)
            }
            Ltr {
                LinearProgressIndicator(
                    progress = { played(p.position, p.duration) },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp).height(2.dp),
                    color = Color(0xFFE0E0E0),
                    trackColor = Color(0xFF4D4D4D),
                    drawStopIndicator = {},
                )
            }
            Spacer(Modifier.height(4.dp))
        }
        return
    }
    if (vm.ytmTheme) {
        // RyM YTM: a flat bar across the screen, the progress as a thin line under it.
        Column(Modifier.fillMaxWidth().background(Color(0xFF212121)).miniGestures(vm, t)) {
            Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(t.thumb, 44.dp, 120, 4.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Marquee(t.title, 15, FontWeight.SemiBold, Color.White)
                    Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Dim, fontSize = 13.sp)
                }
                PlayPause(vm, 30)
            }
            val dur = p.duration
            Ltr {
                LinearProgressIndicator(
                    progress = { played(p.position, dur) },
                    modifier = Modifier.fillMaxWidth().height(2.dp),
                    color = Color.White,
                    trackColor = Color.Transparent,
                    drawStopIndicator = {},
                )
            }
        }
        return
    }
    if (liquidMode > 0) {
        // Liquid Glass: a floating glass card over the blurred cover, white words on it.
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp)
                .liquidGlass(RoundedCornerShape(18.dp), androidx.compose.ui.graphics.lerp(Color(0xFF14141C), tint, 0.35f)).miniGestures(vm, t),
        ) {
            Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(t.thumb, 46.dp, 120, 12.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Marquee(t.title, 15, FontWeight.SemiBold, Color.White)
                    Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Color.White.copy(alpha = 0.72f), fontSize = 13.sp)
                }
                // Play, then next, left to right in Arabic too.
                Ltr { Row(verticalAlignment = Alignment.CenterVertically) {
                    PlayPause(vm, 28)
                    IconButton(p::next) { Icon(Icons.Default.SkipNext, tr("Next"), tint = Color.White) }
                } }
            }
            val dur = p.duration
            Ltr {
                LinearProgressIndicator(
                    progress = { played(p.position, dur) },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(3.dp).clip(RoundedCornerShape(2.dp)),
                    color = Color.White,
                    trackColor = Color.White.copy(alpha = 0.15f),
                    drawStopIndicator = {},
                )
            }
            Spacer(Modifier.height(6.dp))
        }
        return
    }
    if (vm.materialTheme) {
        // RyM Material: a rounded card in the scheme's secondary container, its text and buttons on it.
        val on = MaterialTheme.colorScheme.onSecondaryContainer
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp).clip(RoundedCornerShape(16.dp))
                .background(MaterialTheme.colorScheme.secondaryContainer).miniGestures(vm, t),
        ) {
            Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(t.thumb, 46.dp, 120, 12.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Marquee(t.title, 15, FontWeight.SemiBold, on)
                    Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = on.copy(alpha = 0.75f), fontSize = 13.sp)
                }
                // Play, then next, left to right in Arabic too.
                Ltr { Row(verticalAlignment = Alignment.CenterVertically) {
                    PlayPause(vm, 28, on)
                    IconButton(p::next) { Icon(Icons.Default.SkipNext, tr("Next"), tint = on) }
                } }
            }
            val dur = p.duration
            Ltr {
                LinearProgressIndicator(
                    progress = { played(p.position, dur) },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp).height(3.dp).clip(RoundedCornerShape(2.dp)),
                    color = MaterialTheme.colorScheme.primary,
                    trackColor = on.copy(alpha = 0.15f),
                    drawStopIndicator = {},
                )
            }
            Spacer(Modifier.height(6.dp))
        }
        return
    }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp).clip(RoundedCornerShape(14.dp))
            .background(lerp(Color(0xFF1C1C21), tint, 0.35f)).miniGestures(vm, t),
    ) {
        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(t.thumb, 46.dp, 120, 8.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Marquee(t.title, 15, FontWeight.SemiBold, Color.White)
                Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Dim, fontSize = 13.sp)
            }
            // Play, then next, left to right in Arabic too.
            Ltr { Row(verticalAlignment = Alignment.CenterVertically) {
                PlayPause(vm, 28)
                IconButton(p::next) { Icon(Icons.Default.SkipNext, tr("Next"), tint = Color.White) }
            } }
        }
        val dur = p.duration
        Ltr {
            LinearProgressIndicator(
                progress = { played(p.position, dur) },
                modifier = Modifier.fillMaxWidth().height(2.dp),
                color = Color.White,
                trackColor = Color.White.copy(alpha = 0.15f),
                drawStopIndicator = {},
            )
        }
    }
}

@Composable
private fun PlayPause(vm: AppViewModel, size: Int, tint: Color = Color.White) {
    val p = vm.player
    if (p.loading) {
        CircularProgressIndicator(Modifier.size((size + 14).dp).padding(8.dp), strokeWidth = 2.dp, color = tint)
    } else {
        IconButton(p::toggle) {
            Icon(if (p.playing) Icons.Default.Pause else Icons.Default.PlayArrow, tr(if (p.playing) "Pause" else "Play"), tint = tint, modifier = Modifier.size(size.dp))
        }
    }
}

private enum class Panel { Cover, Lyrics, Queue }

@Composable
fun FullPlayer(vm: AppViewModel, coverTint: Color) {
    // RyM Expressive: the player in the playing cover's own colors (light or dark, as the theme is).
    val look = vm.materialLook
    if (vm.expressiveTheme && look != null) {
        val scheme = materialScheme(look.copy(source = "cover", coverUrl = vm.player.current?.thumb)).first
        MaterialTheme(colorScheme = scheme) {
            androidx.compose.runtime.CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides scheme.onSurface) { PlayerBody(vm, coverTint, true) }
        }
    } else PlayerBody(vm, coverTint, false)
}

@Composable
private fun PlayerBody(vm: AppViewModel, coverTint: Color, expressive: Boolean) {
    // The player is dark: light status bar icons while it's open, even in a light theme. RyM
    // Expressive's follows its scheme, so the icons stay as the theme has them.
    var panel by remember { mutableStateOf(Panel.Cover) }
    androidx.compose.runtime.DisposableEffect(expressive, panel == Panel.Lyrics) {
        fullPlayerUp = !expressive || panel == Panel.Lyrics
        onDispose { fullPlayerUp = false }
    }
    // Back leaves the lyrics or Up next before it closes the player.
    androidx.activity.compose.BackHandler(panel != Panel.Cover) { panel = Panel.Cover }
    // Remorse: the cover's color goes grey everywhere in the player.
    val tint = if (vm.colors?.muted == true) lerp(coverTint, Color(0xFF2A2F38), 0.7f) else coverTint
    val p = vm.player
    val t = p.current ?: return
    val scroll = rememberScrollState()
    var info by remember { mutableStateOf(false) }
    if (info) SongInfoDialog(vm) { info = false }
    // Up next fills the page, so the page goes back to its top for it.
    LaunchedEffect(panel) { if (panel == Panel.Queue) scroll.scrollTo(0) }
    val scrolled by remember { androidx.compose.runtime.derivedStateOf { scroll.value > 0 } }
    val scheme = MaterialTheme.colorScheme
    val flow = !expressive && vm.flowTheme
    val bg = if (flow) Brush.verticalGradient(listOf(lerp(Color.Black, tint, 0.8f), lerp(Color.Black, tint, 0.3f), Color(0xFF0B0B0D)))
    else if (expressive) Brush.verticalGradient(listOf(scheme.surfaceContainerHigh, scheme.surface)) else Brush.verticalGradient(listOf(lerp(Color.Black, tint, 0.55f), lerp(Color.Black, tint, 0.18f), Color.Black))
    // The words and icons: white on the dark player, the scheme's own in RyM Expressive.
    val ink = if (expressive) scheme.onSurface else Color.White
    // The color theme's extras: glass over the cover, Liquid Aurora, the needle meters, dot digits.
    val colors = vm.colors
    val accent = MaterialTheme.colorScheme.primary
    val (bass, vuL, vuR) = rememberLevels((vm.aurora || colors?.vu == true || colors?.heartbeat == true) && p.playing && p.visible)
    Box(Modifier.fillMaxSize().background(bg)) {
    // The cover itself, big and soft, across the whole screen (under the bars too), the colors
    // going dark toward the controls.
    if (!expressive && !flow && vm.coverBackground && (colors == null || colors.glass == 0f)) {
        coil.compose.AsyncImage(
            com.rymplayer.data.thumbSized(t.thumb, 480), null,
            contentScale = androidx.compose.ui.layout.ContentScale.Crop,
            modifier = Modifier.fillMaxSize().blur(60.dp).alpha(if (android.os.Build.VERSION.SDK_INT >= 31) 0.55f else 0.22f),
        )
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.15f), Color.Black.copy(alpha = 0.35f), Color.Black.copy(alpha = 0.85f)))))
    }
    if (colors != null && colors.glass > 0f) {
        // The cover blurred behind see-through panels (the blur needs Android 12; before, a soft fade).
        coil.compose.AsyncImage(
            com.rymplayer.data.thumbSized(t.thumb, 480), null,
            contentScale = androidx.compose.ui.layout.ContentScale.Crop,
            modifier = Modifier.fillMaxSize().blur(28.dp).alpha(0.3f + colors.glass * 0.5f),
        )
    }
    if (vm.aurora) Aurora(coverLights(t.thumb), bass, p.playing, colors?.dark ?: true)
    if (colors?.heartbeat == true) Heartbeat(accent, bass)
    if (panel == Panel.Lyrics) FullLyrics(vm, tint, onClose = { panel = Panel.Cover }, onQueue = { panel = Panel.Queue })
    else Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton({ vm.playerOpen = false }, if (expressive) Modifier.clip(CircleShape).background(scheme.secondaryContainer) else Modifier) {
                Icon(Icons.Default.KeyboardArrowDown, tr("Close"), tint = if (expressive) scheme.onSecondaryContainer else Color.White, modifier = Modifier.size(30.dp))
            }
            Text(tr("Now playing"), Modifier.weight(1f).padding(start = if (expressive) 12.dp else 0.dp), textAlign = if (expressive) TextAlign.Start else TextAlign.Center, fontWeight = FontWeight.SemiBold, fontSize = if (expressive) 19.sp else 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (expressive) ink else Color.White.copy(alpha = 0.8f))
            val context = LocalContext.current
            var sheet by remember { mutableStateOf<String?>(null) }
            // RyM Expressive: rounded tonal buttons, fewer of them (the rest in the ⋮ menu).
            val box = if (expressive) Modifier.padding(horizontal = 3.dp).clip(RoundedCornerShape(14.dp)).background(scheme.surfaceContainerHighest) else Modifier
            IconButton({ sheet = "speed" }, box) { Icon(Icons.Default.Speed, tr("Speed and pitch"), tint = ink) }
            IconButton({ sheet = "sleep" }, box) { Icon(Icons.Default.Bedtime, tr("Sleep timer"), tint = if (vm.sound.sleepAt != 0L) MaterialTheme.colorScheme.primary else ink) }
            if (!expressive) {
                IconButton({ vm.toggleLyricsPill() }) { Icon(Icons.Default.Subtitles, tr("Floating lyrics"), tint = if (vm.lyricsPill) MaterialTheme.colorScheme.primary else ink) }
                IconButton({ shareSong(context, t) }) { Icon(Icons.Default.Share, tr("Share"), tint = ink) }
            }
            when (sheet) {
                "speed" -> SpeedSheet(vm) { sheet = null }
                "sleep" -> SleepSheet(vm) { sheet = null }
            }
            if (expressive) Box {
                var more by remember { mutableStateOf(false) }
                IconButton({ more = true }, box) { Icon(Icons.Default.MoreVert, tr("More"), tint = ink) }
                androidx.compose.material3.DropdownMenu(more, { more = false }, shape = RoundedCornerShape(20.dp)) {
                    androidx.compose.material3.DropdownMenuItem(
                        { Text(tr("Floating lyrics")) }, { more = false; vm.toggleLyricsPill() },
                        leadingIcon = { Icon(Icons.Default.Subtitles, null, tint = if (vm.lyricsPill) scheme.primary else scheme.onSurfaceVariant) },
                    )
                    androidx.compose.material3.DropdownMenuItem({ Text(tr("Share")) }, { more = false; shareSong(context, t) }, leadingIcon = { Icon(Icons.Default.Share, null) })
                    androidx.compose.material3.DropdownMenuItem(
                        { Text(tr("Song menu")) }, { more = false; vm.player.current?.let { vm.menu = com.rymplayer.MenuFor(it, vm.player.index) } },
                        leadingIcon = { Icon(Icons.Default.MoreVert, null) },
                    )
                }
            } else IconButton({ vm.player.current?.let { vm.menu = com.rymplayer.MenuFor(it, vm.player.index) } }) {
                Icon(Icons.Default.MoreVert, tr("More"), tint = ink)
            }
        }
        BoxWithConstraints(Modifier.weight(1f)) {
            val page = maxHeight
            Column(Modifier.fillMaxSize().verticalScroll(scroll, enabled = panel == Panel.Cover)) {
                Column(Modifier.height(page)) {
                    AnimatedContent(panel, transitionSpec = { fadeIn(tween(250)) togetherWith fadeOut(tween(200)) }, modifier = Modifier.weight(1f), label = "panel") { shown ->
                        when (shown) {
                            Panel.Cover -> BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                // The cover breathes: full size while playing, slightly smaller when paused.
                                val scale by animateFloatAsState(if (p.playing) 1f else 0.86f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessLow), label = "cover")
                                // A new song: its cover comes in with a soft zoom.
                                val pop = remember(t.videoId) { Animatable(0.92f) }
                                LaunchedEffect(t.videoId) { pop.animateTo(1f, spring(Spring.DampingRatioLowBouncy, Spring.StiffnessMediumLow)) }
                                val side = minOf(maxWidth, maxHeight) - if (flow) 32.dp else 48.dp
                                // A tap on the cover shows the lyrics (it never skips the song).
                                if (vm.vinyl) {
                                    Vinyl(t.thumb, side, p.playing && !p.loading, vm.sound.speed, if (colors?.glow == true) accent else null, Modifier.clickable { panel = Panel.Lyrics }, muted = colors?.muted == true)
                                } else {
                                    val corner = if (expressive) 28.dp else if (flow) 10.dp else 16.dp * (colors?.round ?: 1f)
                                    val shape = if (colors?.cut == true) androidx.compose.foundation.shape.CutCornerShape(side * 0.12f) else RoundedCornerShape(corner)
                                    Box(
                                        Modifier.scale(if (flow) pop.value else scale * pop.value)
                                            .shadow(if (colors?.glow == true) 36.dp else if (expressive) 6.dp else 24.dp, shape, ambientColor = if (colors?.glow == true) accent else Color.Black, spotColor = if (colors?.glow == true) accent else Color.Black)
                                            .then(if (colors?.coverBorder == true) Modifier.border(2.dp, tint, shape) else Modifier)
                                            .clickable { panel = Panel.Lyrics },
                                    ) { Cover(t.thumb, side, 1080, corner, muted = colors?.muted == true) }
                                }
                            }
                            Panel.Lyrics -> Unit
                            Panel.Queue -> QueueView(vm)
                        }
                    }
                    Column(Modifier.padding(horizontal = 24.dp)) {
                        if (panel == Panel.Cover) CurrentLine(vm, ink) { panel = Panel.Lyrics }
                        if (colors?.vu == true) VuMeters(vuL, vuR, Modifier.padding(bottom = 10.dp))
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                // The gold badge: the song plays lossless (FLAC from the Internet Archive).
                                if (p.lossless) {
                                    Text(
                                        "Hi-Res FLAC", color = Color(0xFFE6C35C), fontSize = 11.sp, fontWeight = FontWeight.Bold,
                                        modifier = Modifier.padding(bottom = 4.dp).clip(RoundedCornerShape(6.dp)).background(Color(0x1FD4AF37)).padding(horizontal = 7.dp, vertical = 2.dp),
                                    )
                                }
                                // A new song: its name and artist rise in, the old ones rise out.
                                AnimatedContent(
                                    t, contentKey = { it.videoId }, label = "song",
                                    transitionSpec = {
                                        (androidx.compose.animation.slideInVertically(tween(320)) { it / 2 } + fadeIn(tween(320))) togetherWith
                                            (androidx.compose.animation.slideOutVertically(tween(220)) { -it / 2 } + fadeOut(tween(180)))
                                    },
                                ) { s ->
                                    Column {
                                        Marquee(s.title, if (expressive) 26 else 22, FontWeight.Bold, ink)
                                        Text(s.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (expressive) scheme.onSurfaceVariant else Color.White.copy(alpha = 0.7f), fontSize = 16.sp, modifier = Modifier.clickable(enabled = com.rymplayer.data.isYouTube(s.videoId)) { vm.goArtist(s) })
                                    }
                                }
                            }
                            val youtube = com.rymplayer.data.isYouTube(t.videoId)
                            if (vm.hasVideo && youtube) {
                                IconButton({ vm.watchVideo(t) }) { Icon(Icons.Default.OndemandVideo, tr("Watch video"), tint = ink) }
                            }
                            if (vm.api.signedIn && youtube) {
                                val liked = t.videoId in vm.liked
                                val heart = if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder
                                if (expressive) androidx.compose.material3.FilledTonalIconButton({ vm.toggleLike(t) }, Modifier.size(52.dp)) { Icon(heart, tr("Like")) }
                                else IconButton({ vm.toggleLike(t) }) { Icon(heart, tr("Like"), tint = if (liked) MaterialTheme.colorScheme.primary else Color.White) }
                            }
                        }
                        SeekBar(vm, tint, expressive)
                        // Big rounded buttons, then the row of small ones.
                        if (flow) Transport(vm)
                        else if (expressive) BigTransport(vm, scheme.primary, scheme.onPrimary, scheme.tertiaryContainer, scheme.onTertiaryContainer)
                        else BigTransport(vm, Color.White.copy(alpha = 0.14f), Color.White, lerp(tint, Color.White, 0.75f), lerp(Color.Black, tint, 0.45f))
                        ActionRow(
                            vm,
                            ink = if (expressive) scheme.onSurfaceVariant else Color.White,
                            lit = if (expressive) scheme.primary else lerp(tint, Color.White, 0.75f),
                            queueOpen = panel == Panel.Queue,
                            // Flow's transport has these two beside play.
                            modes = !flow,
                            onInfo = { info = true },
                            onLyrics = { panel = Panel.Lyrics },
                            onQueue = { panel = if (panel == Panel.Queue) Panel.Cover else Panel.Queue },
                        )
                    }
                }
                if (panel == Panel.Cover) {
                    LyricsCard(vm, tint) { panel = Panel.Lyrics }
                    // Asked for only once the page is scrolled to it.
                    if (scrolled) {
                        ArtistCard(vm, ink)
                        DetailsCard(vm, ink)
                    }
                }
            }
        }
    }
    }
}

/** Previous, play / pause (rounder when paused) and next, as big rounded buttons. */
@Composable
private fun BigTransport(vm: AppViewModel, side: Color, onSide: Color, play: Color, onPlay: Color) {
    val p = vm.player
    Ltr {
        Row(Modifier.fillMaxWidth().padding(top = 12.dp, bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(72.dp).clip(CircleShape).background(side).clickable(onClick = p::prev), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.SkipPrevious, tr("Previous"), tint = onSide, modifier = Modifier.size(34.dp))
            }
            val corner by animateDpAsState(if (p.playing) 24.dp else 36.dp, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessLow), label = "play")
            Box(Modifier.weight(1f).height(72.dp).clip(RoundedCornerShape(corner)).background(play).clickable(onClick = p::toggle), contentAlignment = Alignment.Center) {
                if (p.loading) {
                    CircularProgressIndicator(Modifier.size(32.dp), color = onPlay, strokeWidth = 3.dp)
                } else {
                    Icon(if (p.playing) Icons.Default.Pause else Icons.Default.PlayArrow, tr(if (p.playing) "Pause" else "Play"), tint = onPlay, modifier = Modifier.size(40.dp))
                }
            }
            Box(Modifier.size(72.dp).clip(CircleShape).background(side).clickable(onClick = p::next), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.SkipNext, tr("Next"), tint = onSide, modifier = Modifier.size(34.dp))
            }
        }
    }
}

/** The small buttons under the player: info, lyrics, shuffle, repeat, save, up next. */
@Composable
private fun ActionRow(vm: AppViewModel, ink: Color, lit: Color, queueOpen: Boolean, modes: Boolean, onInfo: () -> Unit, onLyrics: () -> Unit, onQueue: () -> Unit) {
    val p = vm.player
    val t = p.current ?: return
    // The song picked, so the dialog stays when the next one starts.
    var saving by remember { mutableStateOf<com.rymplayer.data.Track?>(null) }
    saving?.let { SaveToPlaylist(vm, it) { saving = null } }
    Ltr {
        Row(Modifier.fillMaxWidth().padding(bottom = 6.dp)) {
            ActionCell(Icons.Default.Info, tr("Song info"), ink, onClick = onInfo)
            ActionCell(Icons.Default.Lyrics, tr("Lyrics"), ink, onClick = onLyrics)
            if (modes) ActionCell(Icons.Default.Shuffle, tr("Shuffle up next"), ink) { p.shuffleUpNext() }
            if (modes) ActionCell(
                if (p.repeatOne) Icons.Default.RepeatOne else Icons.Default.Repeat,
                tr(when (p.repeatMode) { 2 -> "Repeat this song"; 1 -> "Repeat all"; else -> "Repeat" }),
                if (p.repeatMode != 0) lit else ink,
            ) { p.cycleRepeat() }
            if (vm.api.signedIn && com.rymplayer.data.isYouTube(t.videoId)) {
                ActionCell(Icons.AutoMirrored.Filled.PlaylistAdd, tr("Save to playlist"), ink) { saving = t }
            }
            ActionCell(Icons.AutoMirrored.Filled.QueueMusic, tr("Up next"), if (queueOpen) lit else ink, onClick = onQueue)
        }
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.ActionCell(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, ink: Color, onClick: () -> Unit) {
    Box(Modifier.weight(1f).height(46.dp).clip(CircleShape).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Icon(icon, label, tint = ink, modifier = Modifier.size(22.dp))
    }
}

/** The seek bar's line: what has played ripples while the song plays, the rest is straight. */
@Composable
private fun WavyTrack(played: Float, moving: Boolean, active: Color, inactive: Color) {
    val height by animateDpAsState(if (moving) 3.dp else 0.dp, tween(400), label = "wave")
    var turn: androidx.compose.runtime.State<Float>? = null
    if (moving) {
        turn = rememberInfiniteTransition(label = "wave").animateFloat(0f, 1f, infiniteRepeatable(tween(1400, easing = androidx.compose.animation.core.LinearEasing)), label = "turn")
    }
    androidx.compose.foundation.Canvas(Modifier.fillMaxWidth().height(14.dp)) {
        val mid = size.height / 2
        val end = size.width * played.coerceIn(0f, 1f)
        val wave = 30.dp.toPx()
        val amp = height.toPx()
        val line = 4.dp.toPx()
        // Read while drawing, so the wave redraws without recomposing.
        val phase = turn?.value ?: 0f
        val path = androidx.compose.ui.graphics.Path()
        path.moveTo(0f, mid)
        var x = 0f
        while (x < end) {
            x = (x + 3f).coerceAtMost(end)
            path.lineTo(x, mid + amp * kotlin.math.sin((x / wave - phase) * 2f * kotlin.math.PI.toFloat()))
        }
        drawPath(path, active, style = androidx.compose.ui.graphics.drawscope.Stroke(line, cap = androidx.compose.ui.graphics.StrokeCap.Round))
        drawLine(inactive, Offset(end, mid), Offset(size.width, mid), line, cap = androidx.compose.ui.graphics.StrokeCap.Round)
    }
}

/** The song's facts: artist, album, the day it came out, views and the words under the video. */
@Composable
private fun SongInfo(vm: AppViewModel, ink: Color) {
    val t = vm.player.current ?: return
    var details by remember(t.videoId) { mutableStateOf<com.rymplayer.data.SongDetails?>(null) }
    LaunchedEffect(t.videoId) {
        if (com.rymplayer.data.isYouTube(t.videoId)) details = runCatching { vm.api.details(t.videoId) }.getOrNull()
    }
    val content = androidx.compose.ui.text.TextStyle(textDirection = androidx.compose.ui.text.style.TextDirection.Content)
    Text(t.title, color = ink, fontSize = 18.sp, fontWeight = FontWeight.Bold, style = content)
    Text(listOf(t.artist, t.album).filter { it.isNotBlank() }.joinToString(" · "), color = ink.copy(alpha = 0.7f), fontSize = 14.sp, style = content)
    val d = details ?: return
    if (d.views > 0) Text(countOf(d.views, "views").replace("${d.views}", fmt("%,d", d.views)), color = ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 10.dp))
    if (d.published.isNotEmpty()) Text("${tr("Published")} ${d.published}", color = ink.copy(alpha = 0.7f), fontSize = 13.sp)
    if (d.description.isNotBlank()) {
        var open by remember(t.videoId) { mutableStateOf(false) }
        Text(
            d.description, Modifier.padding(top = 10.dp).clickable { open = !open },
            color = ink.copy(alpha = 0.8f), fontSize = 13.sp, maxLines = if (open) Int.MAX_VALUE else 4, overflow = TextOverflow.Ellipsis, style = content,
        )
    }
}

/** The details under the artist card. */
@Composable
private fun DetailsCard(vm: AppViewModel, ink: Color) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(RoundedCornerShape(18.dp)).background(ink.copy(alpha = 0.08f)).padding(20.dp)) {
        SongInfo(vm, ink)
    }
}

/** The same details, from the info button. */
@Composable
private fun SongInfoDialog(vm: AppViewModel, onDismiss: () -> Unit) {
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onDismiss) { Text(tr("Close")) } },
        text = { Column(Modifier.verticalScroll(rememberScrollState())) { SongInfo(vm, MaterialTheme.colorScheme.onSurface) } },
    )
}

/** How much of the song has played (0 to 1); 0 until both numbers are real (right after unlocking). */
private fun played(position: Float, duration: Float): Float =
    if (duration > 0f && duration.isFinite() && position.isFinite()) (position / duration).coerceIn(0f, 1f) else 0f

/** The cover's color at the level all the RyM apps use for lyrics: dark enough for white lines. */
private fun lyricsBackground(tint: Color): Color {
    val max = maxOf(tint.red, tint.green, tint.blue)
    if (max < 0.04f) return Color(0xFF484850)
    val k = (150f / 255f) / max
    return Color(tint.red * k, tint.green * k, tint.blue * k)
}

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun SeekBar(vm: AppViewModel, tint: Color, expressive: Boolean, wavy: Boolean = true) {
    val p = vm.player
    val t = p.current ?: return
    val scheme = MaterialTheme.colorScheme
    val colors = vm.colors
    val dur = p.duration.takeIf { it.isFinite() && it > 0f } ?: 0f
    // A new song forgets an old drag.
    var dragging by remember(t.videoId) { mutableStateOf<Float?>(null) }
    // Locking the screen mid-touch cancels the drag without "finished": the thumb (a white
    // line) stayed stuck where the finger was while the song went on. Leaving forgets it.
    val lifecycle = androidx.compose.ui.platform.LocalLifecycleOwner.current
    androidx.compose.runtime.DisposableEffect(lifecycle) {
        val watch = androidx.lifecycle.LifecycleEventObserver { _, e ->
            if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP || e == androidx.lifecycle.Lifecycle.Event.ON_RESUME) dragging = null
        }
        lifecycle.lifecycle.addObserver(watch)
        onDispose { lifecycle.lifecycle.removeObserver(watch) }
    }
    val shown = (dragging ?: p.position).takeIf { it.isFinite() } ?: 0f
    Ltr {
        Slider(
            value = shown.coerceIn(0f, dur.coerceAtLeast(1f)),
            onValueChange = { dragging = it },
            onValueChangeFinished = { dragging?.let(p::seekTo); dragging = null },
            valueRange = 0f..dur.coerceAtLeast(1f),
            // The cover's color on the bar (it eases into the next song's).
            colors = if (expressive) SliderDefaults.colors(thumbColor = scheme.primary, activeTrackColor = scheme.primary, inactiveTrackColor = scheme.secondaryContainer)
            else SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = lerp(tint, Color.White, 0.45f), inactiveTrackColor = Color.White.copy(alpha = 0.2f)),
        thumb = { Box(Modifier.size(14.dp).clip(CircleShape).background(if (expressive) MaterialTheme.colorScheme.primary else Color.White)) },
        track = {
            WavyTrack(
                shown / dur.coerceAtLeast(1f), wavy && p.playing && p.visible,
                if (expressive) MaterialTheme.colorScheme.primary else lerp(tint, Color.White, 0.6f),
                if (expressive) MaterialTheme.colorScheme.secondaryContainer else Color.White.copy(alpha = 0.2f),
            )
        },
        )
    }
    Ltr {
        Row {
            val digits = if (colors?.dotClock == true) DotDigits else null
            Text(fmtTime(dragging ?: p.position), color = Dim, fontSize = if (digits != null) 15.sp else 12.sp, fontFamily = digits)
            Spacer(Modifier.weight(1f))
            Text(fmtTime(dur), color = Dim, fontSize = if (digits != null) 15.sp else 12.sp, fontFamily = digits)
        }
    }
}

/** Previous, play / pause, next and repeat. */
@Composable
private fun Transport(vm: AppViewModel) {
    val p = vm.player
    Ltr {
        Row(Modifier.fillMaxWidth().padding(vertical = 10.dp), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            IconButton({ p.shuffleUpNext() }, Modifier.size(48.dp)) { Icon(Icons.Default.Shuffle, tr("Shuffle up next"), tint = Color.White) }
            IconButton(p::prev, Modifier.size(56.dp)) { Icon(Icons.Default.SkipPrevious, tr("Previous"), tint = Color.White, modifier = Modifier.size(36.dp)) }
            Box(Modifier.size(76.dp).clip(CircleShape).background(Color.White).clickable(onClick = p::toggle), contentAlignment = Alignment.Center) {
                if (p.loading) {
                    CircularProgressIndicator(Modifier.size(34.dp), color = Color.Black, strokeWidth = 3.dp)
                } else {
                    Icon(if (p.playing) Icons.Default.Pause else Icons.Default.PlayArrow, tr(if (p.playing) "Pause" else "Play"), tint = Color.Black, modifier = Modifier.size(40.dp))
                }
            }
            IconButton(p::next, Modifier.size(56.dp)) { Icon(Icons.Default.SkipNext, tr("Next"), tint = Color.White, modifier = Modifier.size(36.dp)) }
            // Repeat this song.
            IconButton({ p.cycleRepeat() }, Modifier.size(48.dp)) {
                Icon(
                    if (p.repeatOne) Icons.Default.RepeatOne else Icons.Default.Repeat,
                    tr(when (p.repeatMode) { 2 -> "Repeat this song"; 1 -> "Repeat all"; else -> "Repeat" }),
                    tint = if (p.repeatMode != 0) MaterialTheme.colorScheme.primary else Color.White.copy(alpha = 0.7f),
                    modifier = Modifier.size(28.dp),
                )
            }
        }
    }
}

/** The lyrics over the whole screen, the cover blurred behind them, the controls under them. */
@Composable
private fun FullLyrics(vm: AppViewModel, tint: Color, onClose: () -> Unit, onQueue: () -> Unit) {
    val t = vm.player.current ?: return
    val context = LocalContext.current
    val base = lerp(Color.Black, tint, 0.35f)
    val sung = lerp(base, Color.White, 0.72f)
    var controls by remember { mutableStateOf(true) }
    var touched by remember { mutableIntStateOf(0) }
    var info by remember { mutableStateOf(false) }
    if (info) SongInfoDialog(vm) { info = false }
    LaunchedEffect(touched, vm.player.playing) {
        controls = true
        kotlinx.coroutines.delay(8_000)
        // Not while a screen reader is on: the buttons have to stay where they were found.
        val reader = context.getSystemService(android.view.accessibility.AccessibilityManager::class.java)
        if (vm.player.playing && vm.lyrics?.synced?.isNotEmpty() == true && reader?.isTouchExplorationEnabled != true) controls = false
    }
    Box(
        Modifier.fillMaxSize().background(base).pointerInput(Unit) {
            // Only watching: the touch still reaches the lines and buttons.
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                touched++
            }
        },
    ) {
        // Android 12 and newer blur it; older ones stretch a tiny copy, which is soft enough.
        val px = if (android.os.Build.VERSION.SDK_INT >= 31) 480 else 32
        coil.compose.AsyncImage(
            com.rymplayer.data.thumbSized(t.thumb, px), null,
            contentScale = androidx.compose.ui.layout.ContentScale.Crop,
            modifier = Modifier.fillMaxSize().blur(80.dp).alpha(0.75f),
        )
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.4f)))
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClose) { Icon(Icons.Default.KeyboardArrowDown, tr("Close"), tint = Color.White, modifier = Modifier.size(30.dp)) }
                Cover(t.thumb, 44.dp, 160, 8.dp, muted = vm.colors?.muted == true)
                Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                    Text(t.title, color = Color.White, fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.artist, color = Color.White.copy(alpha = 0.7f), fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (vm.api.signedIn && com.rymplayer.data.isYouTube(t.videoId)) {
                    val liked = t.videoId in vm.liked
                    IconButton({ vm.toggleLike(t) }) { Icon(if (liked) Icons.Default.Favorite else Icons.Default.FavoriteBorder, tr("Like"), tint = Color.White) }
                }
                IconButton({ shareSong(context, t) }) { Icon(Icons.Default.Share, tr("Share"), tint = Color.White) }
                IconButton({ vm.menu = com.rymplayer.MenuFor(t, vm.player.index) }) { Icon(Icons.Default.MoreVert, tr("More"), tint = Color.White) }
            }
            LyricsPills(vm, sung)
            Box(Modifier.weight(1f).fillMaxWidth()) { LyricsLines(vm, sung, top = 40.dp) }
            androidx.compose.animation.AnimatedVisibility(
                controls,
                enter = androidx.compose.animation.expandVertically() + fadeIn(),
                exit = androidx.compose.animation.shrinkVertically() + fadeOut(),
            ) {
            Column(Modifier.padding(horizontal = 24.dp)) {
                SeekBar(vm, tint, false, wavy = false)
                Transport(vm)
                Ltr {
                    Row(Modifier.fillMaxWidth().padding(bottom = 4.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                        IconButton({ info = true }) { Icon(Icons.Default.Info, tr("Song info"), tint = Color.White) }
                        IconButton(onQueue) { Icon(Icons.AutoMirrored.Filled.QueueMusic, tr("Up next"), tint = Color.White) }
                    }
                }
            }
            }
        }
    }
}

/** The line being sung, small, under the cover. */
@Composable
private fun CurrentLine(vm: AppViewModel, ink: Color, onClick: () -> Unit) {
    val line = vm.lyricLine?.let { vm.lyrics?.synced?.getOrNull(it)?.second }.orEmpty()
    Box(Modifier.fillMaxWidth().height(30.dp).clickable(enabled = line.isNotBlank(), onClick = onClick), contentAlignment = Alignment.CenterStart) {
        AnimatedContent(line, transitionSpec = { fadeIn(tween(250)) togetherWith fadeOut(tween(150)) }, label = "now") {
            Text(
                it, Modifier.fillMaxWidth(), color = ink, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = androidx.compose.ui.text.TextStyle(textDirection = androidx.compose.ui.text.style.TextDirection.Content),
            )
        }
    }
}

/** A window on the lyrics under the player; a tap or Show opens them in full. */
@Composable
private fun LyricsCard(vm: AppViewModel, tint: Color, onShow: () -> Unit) {
    val bg = lyricsBackground(tint)
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(RoundedCornerShape(18.dp)).background(bg)) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Lyrics"), Modifier.weight(1f), color = Color.White, fontWeight = FontWeight.Bold, fontSize = 16.sp)
            TextButton(onShow) { Text(tr("Show"), color = Color.White, fontWeight = FontWeight.Bold) }
        }
        Box(Modifier.fillMaxWidth().height(320.dp)) {
            LyricsLines(vm, lerp(bg, Color.White, 0.72f), top = 16.dp)
        }
    }
}

/** The playing artist: photo, name and followers; a tap opens their page. */
@Composable
private fun ArtistCard(vm: AppViewModel, ink: Color) {
    val t = vm.player.current ?: return
    if (t.artist.isBlank() || !com.rymplayer.data.isYouTube(t.videoId)) return
    val name = t.artist.substringBefore(", ")
    var artist by remember(t.artistId, name) { mutableStateOf<com.rymplayer.data.ArtistHeader?>(null) }
    LaunchedEffect(t.artistId, name) {
        artist = runCatching { (t.artistId ?: vm.api.artistIdFor(name))?.let { vm.api.artistCard(it) } }.getOrNull()
    }
    val a = artist ?: return
    // A wide window (tablet, desktop) would stretch it into a strip that cuts the face off.
    Column(
        Modifier.fillMaxWidth().wrapContentWidth().widthIn(max = 560.dp).fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp).clip(RoundedCornerShape(18.dp))
            .background(ink.copy(alpha = 0.08f)).clickable { vm.goArtist(t) },
    ) {
        coil.compose.AsyncImage(
            a.photo, a.name, contentScale = androidx.compose.ui.layout.ContentScale.Crop, alignment = Alignment.TopCenter,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
        )
        Column(Modifier.padding(horizontal = 20.dp, vertical = 14.dp)) {
            Text(tr("About the artist"), color = ink.copy(alpha = 0.6f), fontSize = 12.sp)
            Text(a.name, color = ink, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            if (a.followers.isNotEmpty()) Text(a.followers, color = ink.copy(alpha = 0.7f), fontSize = 13.sp)
        }
    }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun BoxScope.LyricsLines(vm: AppViewModel, sung: Color, top: androidx.compose.ui.unit.Dp = 90.dp) {
    val l = vm.lyrics
    if (l == null) {
        Text(vm.lyricsStatus, color = sung, fontWeight = FontWeight.Bold, fontSize = 18.sp, modifier = Modifier.align(Alignment.Center))
        return
    }
    val state = rememberLazyListState()
    if (l.synced.isEmpty()) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(22.dp)) {
            item { Text(tr("These lyrics aren't synced to the song"), color = sung, fontSize = 13.sp, modifier = Modifier.padding(bottom = 12.dp)) }
            itemsIndexed(l.plain) { i, s ->
                Column(Modifier.padding(vertical = 4.dp)) {
                    Text(s, color = Color.White, fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.Bold)
                    vm.lyricsRomaji.getOrNull(i)?.takeIf { it.isNotBlank() }?.let { Text(it, color = Color.White.copy(alpha = 0.6f), fontSize = 14.sp, lineHeight = 18.sp, fontStyle = androidx.compose.ui.text.font.FontStyle.Italic) }
                    vm.lyricsTranslation.getOrNull(i)?.takeIf { it.isNotBlank() }?.let { Text(it, color = Color.White.copy(alpha = 0.75f), fontSize = 14.sp, lineHeight = 18.sp, fontWeight = FontWeight.SemiBold) }
                }
            }
            item { Text("${tr("Lyrics from")} ${l.source}", color = sung, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 18.dp)) }
        }
        return
    }
    val cur = vm.lyricLine
    // Lyric cards: lines picked with a long press (up to 3), shared as a picture.
    var picked by remember(l) { mutableStateOf(listOf<Int>()) }
    fun pick(i: Int) {
        picked = if (i in picked) picked - i else if (picked.size < 3) (picked + i).sorted() else picked
    }
    var viewport by remember { mutableFloatStateOf(0f) }
    // As Apple Music does it: one size for every line, the sung one white and sharp near the top,
    // the rest dimmer and softer the farther they are; while the finger scrolls, they're all clear.
    val dragged by state.interactionSource.collectIsDraggedAsState()
    val density = androidx.compose.ui.platform.LocalDensity.current
    LaunchedEffect(cur) {
        if (cur == null) return@LaunchedEffect
        // One row of the line before stays in sight above the sung one.
        val at = with(density) { (lyricStyle.lineHeight.toPx() + 26.dp.toPx() - top.toPx()).coerceAtLeast(0f) }
        val item = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == cur }
        if (item != null) state.animateScrollBy(item.offset - at, tween(600, easing = FastOutSlowInEasing))
        else state.animateScrollToItem(cur, -at.toInt())
    }
    // Room under the last lines, so they reach the same place near the top.
    val tail = with(density) { (viewport * 0.72f).toDp() }.coerceAtLeast(90.dp)
    LazyColumn(
        state = state,
        modifier = Modifier.fillMaxSize().onSizeChanged { viewport = it.height.toFloat() }.fadeEdges(28.dp, 40.dp),
        contentPadding = PaddingValues(start = 22.dp, end = 22.dp, top = top, bottom = tail),
        verticalArrangement = Arrangement.spacedBy(26.dp),
    ) {
        itemsIndexed(l.synced) { i, (time, line) ->
            // In the colour, not a layer: a faded layer would clip the blur at the line's edges.
            val bright by animateFloatAsState(lyricAlpha(i, cur), tween(400), label = "line")
            val color = Color.White.copy(alpha = bright)
            // Android 12 and newer can blur; older ones only fade.
            val soft by animateDpAsState(
                if (dragged || picked.isNotEmpty()) 0.dp else lyricBlur(i, cur).dp,
                tween(400), label = "soft",
            )
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp))
                    .background(if (i in picked) Color.White.copy(alpha = 0.16f) else Color.Transparent)
                    .combinedClickable(onClick = { if (picked.isNotEmpty()) pick(i) else vm.player.seekTo(time) }, onLongClick = { pick(i) })
                    .blur(soft, BlurredEdgeTreatment.Unbounded),
            ) {
                // Word by word (sources with word times): the sung line fills as it's sung.
                val words = l.words.getOrNull(i)?.takeIf { it.isNotEmpty() && i == cur }
                if (words != null) {
                    val next = l.synced.getOrNull(i + 1)?.first
                    SungLine(vm, words, next)
                } else if (line.isBlank() && i == cur) InstrumentalDots()
                else Text(line.ifEmpty { "♪" }, color = color, modifier = Modifier.fillMaxWidth(), style = lyricStyle)
                // A Japanese song's romaji and English, small under the line.
                vm.lyricsRomaji.getOrNull(i)?.takeIf { it.isNotBlank() }?.let {
                    Text(it, color = color.copy(alpha = color.alpha * 0.65f), fontSize = 15.sp, lineHeight = 19.sp, fontStyle = androidx.compose.ui.text.font.FontStyle.Italic, modifier = Modifier.padding(top = 2.dp))
                }
                vm.lyricsTranslation.getOrNull(i)?.takeIf { it.isNotBlank() }?.let {
                    Text(it, color = color.copy(alpha = color.alpha * 0.8f), fontSize = 15.sp, lineHeight = 19.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 2.dp))
                }
            }
        }
        item { Text("${tr("Lyrics from")} ${l.source}", color = sung, fontSize = 12.sp, fontWeight = FontWeight.SemiBold) }
    }
    if (picked.isNotEmpty()) {
        val ctx = LocalContext.current
        val scope = androidx.compose.runtime.rememberCoroutineScope()
        val accent = MaterialTheme.colorScheme.primary.toArgb()
        Row(
            Modifier.align(Alignment.BottomCenter).padding(12.dp).clip(RoundedCornerShape(24.dp)).background(Color.Black.copy(alpha = 0.75f)).padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton({
                val t = vm.player.current ?: return@TextButton
                val lines = picked.mapNotNull { l.synced.getOrNull(it)?.second }.filter { it.isNotBlank() }
                picked = emptyList()
                scope.launch { runCatching { LyricCard.share(ctx, t, lines, accent) }.onFailure { vm.player.message = "${tr("Lyric card")}: ${it.message}" } }
            }) { Text("${tr("Share as a card")} (${picked.size})", color = Color.White, fontWeight = FontWeight.SemiBold) }
            TextButton({ picked = emptyList() }) { Text(tr("Cancel"), color = Color.White.copy(alpha = 0.7f)) }
        }
    }
}

/** The line being sung, filling letter by letter; the whole line is one text, so Arabic stays joined. */
@Composable
private fun SungLine(vm: AppViewModel, words: List<Pair<Float, String>>, next: Float?) {
    val joined = words.joinToString("") { it.second }
    val text = joined.trim()
    val lead = joined.length - joined.trimStart().length
    var layout by remember(text) { mutableStateOf<TextLayoutResult?>(null) }
    var sung by remember(words) { mutableFloatStateOf(0f) }
    LaunchedEffect(words, next, vm.player.playing, vm.player.visible, vm.player.seeks) {
        // Every frame, so the fill glides; it's read only while drawing.
        while (true) {
            sung = com.rymplayer.data.WordTimes.sungChars(words, next ?: Float.MAX_VALUE, vm.player.exactPosition()) - lead
            if (!vm.player.playing || !vm.player.visible) break
            androidx.compose.runtime.withFrameNanos { }
        }
    }
    Box {
        Text(text, color = Color.White.copy(alpha = 0.38f), modifier = Modifier.fillMaxWidth(), style = lyricStyle, onTextLayout = { layout = it })
        Text(
            text, color = Color.White, style = lyricStyle,
            modifier = Modifier.fillMaxWidth().clearAndSetSemantics {}.drawWithContent {
                val l = layout ?: return@drawWithContent
                if (sung >= text.length) drawContent() else clipPath(sungPath(l, sung)) { this@drawWithContent.drawContent() }
            },
        )
    }
    // A long break after the line's last word: the dots wait it out.
    if (next != null && next - words.last().first > com.rymplayer.data.WordTimes.LAST_WORD_SECS + 4f) {
        val done by remember(words) { derivedStateOf { sung >= text.length } }
        if (done) InstrumentalDots()
    }
}

/** The shape of the first [sung] characters: whole ones, and part of the next from its own side. */
private fun sungPath(l: TextLayoutResult, sung: Float): androidx.compose.ui.graphics.Path {
    val length = l.layoutInput.text.length
    val n = sung.coerceIn(0f, length.toFloat())
    val whole = n.toInt()
    val path = l.getPathForRange(0, whole)
    if (whole < length) {
        val box = l.getBoundingBox(whole)
        val w = box.width * (n - whole)
        val rtl = l.getBidiRunDirection(whole) == androidx.compose.ui.text.style.ResolvedTextDirection.Rtl
        path.addRect(
            if (rtl) androidx.compose.ui.geometry.Rect(box.right - w, box.top, box.right, box.bottom)
            else androidx.compose.ui.geometry.Rect(box.left, box.top, box.left + w, box.bottom),
        )
    }
    return path
}

/** Lines dissolve at the top and bottom instead of being cut. */
private fun Modifier.fadeEdges(top: androidx.compose.ui.unit.Dp, bottom: androidx.compose.ui.unit.Dp) =
    graphicsLayer(compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen).drawWithContent {
        drawContent()
        val t = top.toPx()
        val b = bottom.toPx()
        val clear = listOf(Color.Transparent, Color.Black)
        drawRect(Brush.verticalGradient(clear, startY = 0f, endY = t), size = size.copy(height = t), blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
        drawRect(
            Brush.verticalGradient(clear.reversed(), startY = size.height - b, endY = size.height),
            topLeft = androidx.compose.ui.geometry.Offset(0f, size.height - b), size = size.copy(height = b),
            blendMode = androidx.compose.ui.graphics.BlendMode.DstIn,
        )
    }

/** A sung line: big and heavy, and an Arabic one starts from the right. */
private val lyricStyle = androidx.compose.ui.text.TextStyle(
    fontSize = 30.sp, lineHeight = 37.sp, fontWeight = FontWeight.ExtraBold,
    textDirection = androidx.compose.ui.text.style.TextDirection.Content,
)

/** Three breathing dots while a part with no words plays. */
@Composable
private fun InstrumentalDots() {
    val breath = rememberInfiniteTransition(label = "dots")
    Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        repeat(3) { n ->
            val a by breath.animateFloat(
                0.25f, 1f,
                infiniteRepeatable(tween(700, delayMillis = n * 220), RepeatMode.Reverse), label = "dot",
            )
            Box(Modifier.size(12.dp).alpha(a).clip(CircleShape).background(Color.White))
        }
    }
}

/**
 * One pill per source (LRCLIB | NetEase | KuGou | Genius | YouTube Music), the one showing lit;
 * a tap shows that source's lyrics (the next LRCLIB version when LRCLIB already shows). Sources
 * that had nothing are dimmed once every source was asked.
 */
@Composable
private fun LyricsPills(vm: AppViewModel, sung: Color) {
    val shown = vm.lyrics
    val active = shown?.let(com.rymplayer.data.LyricSources::provider)
    val asked = vm.lyricsSources.isNotEmpty()
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // The translation under each line (Arabic for songs in other languages when the app is in
        // Arabic, English for Japanese songs otherwise): on and off right here.
        if (shown != null && (shown.translation.isNotEmpty() || com.rymplayer.data.Translate.wantsTranslation(shown))) {
            val on = vm.translateLyrics
            Row(
                Modifier.clip(RoundedCornerShape(14.dp))
                    .background(if (on) Color.White else Color.Black.copy(alpha = 0.25f))
                    .clickable { vm.toggleTranslateLyrics() }
                    .padding(start = 8.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Default.Translate, null, tint = if (on) Color.Black else Color.White.copy(alpha = 0.9f), modifier = Modifier.size(15.dp))
                Spacer(Modifier.width(5.dp))
                Text(tr("Translation"), color = if (on) Color.Black else Color.White.copy(alpha = 0.9f), fontSize = 12.sp, fontWeight = FontWeight.Bold)
            }
        }
        for (p in com.rymplayer.data.LyricSources.PROVIDERS) {
            val versions = vm.lyricsSources.filter { com.rymplayer.data.LyricSources.provider(it) == p }
            val at = versions.indexOfFirst { it == shown }
            val text = if (p == com.rymplayer.data.LyricSources.LRCLIB && versions.size > 1 && at >= 0) "$p ${at + 1}/${versions.size}" else p
            val on = active == p
            val enabled = !asked || versions.isNotEmpty()
            Text(
                text,
                color = if (on) Color.Black else Color.White.copy(alpha = if (enabled) 0.9f else 0.35f),
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.clip(RoundedCornerShape(14.dp))
                    .background(if (on) Color.White else Color.Black.copy(alpha = 0.25f))
                    .clickable(enabled = enabled) { vm.pickSource(p) }
                    .padding(horizontal = 12.dp, vertical = 5.dp),
            )
        }
        if (vm.lookingForSources) CircularProgressIndicator(Modifier.size(16.dp), color = sung, strokeWidth = 2.dp)
    }
}

/** How long a song in Up next is held before it lifts out to be moved. */
private const val HOLD_MS = 2000L

/** The lifted song's row: a little lighter than the panel. */
private val LiftedRow = Color(0xFF2A2A30)

/**
 * Moving a song in Up next: held for 2 s it lifts (pops out), follows the finger while the rows
 * it passes make room, and on release it settles into its new place (pops back in).
 */
private class QueueDrag(private val list: LazyListState, private val scope: CoroutineScope, private val move: (Int, Int) -> Unit) {
    /** The lifted row, while it is held. */
    var index by mutableStateOf<Int?>(null)
        private set
    /** The row just let go, gliding back into its place by [settle]. */
    var dropped by mutableStateOf<Int?>(null)
        private set
    val settle = Animatable(0f)
    private var startOffset by mutableIntStateOf(0)
    private var delta by mutableFloatStateOf(0f)
    /** The list as laid out when a row last moved: the next move waits for a new layout. */
    private var movedIn: LazyListLayoutInfo? = null

    private val lifted get() = index?.let { i -> list.layoutInfo.visibleItemsInfo.firstOrNull { it.index == i } }

    /** How far the lifted row is drawn from its place in the list, so it stays under the finger. */
    val offset: Float get() = lifted?.let { startOffset + delta - it.offset } ?: 0f

    fun start(at: Offset): Boolean {
        val row = list.layoutInfo.visibleItemsInfo.firstOrNull { at.y.toInt() in it.offset..(it.offset + it.size) } ?: return false
        index = row.index
        startOffset = row.offset
        delta = 0f
        return true
    }

    fun drag(by: Float) {
        delta += by
        if (list.layoutInfo === movedIn) return
        val row = lifted ?: return
        val middle = (row.offset + offset + row.size / 2f).toInt()
        val target = list.layoutInfo.visibleItemsInfo.firstOrNull { it.index != row.index && middle in it.offset..(it.offset + it.size) } ?: return
        // The list keeps its first row in place; when that row moves, keep the list still instead.
        if (row.index == list.firstVisibleItemIndex || target.index == list.firstVisibleItemIndex) {
            list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
        }
        move(row.index, target.index)
        movedIn = list.layoutInfo
        index = target.index
    }

    /** Near the top or bottom edge, in the way it's being moved: how far the list scrolls this frame. */
    fun edgeScroll(): Float {
        val row = lifted ?: return 0f
        val info = list.layoutInfo
        val top = row.offset + offset
        val bottom = top + row.size
        val zone = row.size / 2f
        return when {
            delta < 0 && top < info.viewportStartOffset + zone -> -((info.viewportStartOffset + zone - top) / 4f).coerceAtMost(30f)
            delta > 0 && bottom > info.viewportEndOffset - zone -> ((bottom - info.viewportEndOffset + zone) / 4f).coerceAtMost(30f)
            else -> 0f
        }
    }

    fun end() {
        val i = index ?: return
        val from = offset
        dropped = i
        index = null
        // Started at once, so the row doesn't show at its place for a frame before gliding there.
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            settle.snapTo(from)
            settle.animateTo(0f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMediumLow))
            dropped = null
        }
    }
}

/**
 * Up next: songs played before (dimmed; Previous goes back to them), the playing one, what comes
 * next. A tap plays a song, ⋮ opens its menu; held for 2 seconds it lifts out and can be dragged
 * to its new place.
 */
@Composable
private fun QueueView(vm: AppViewModel) {
    val p = vm.player
    val state = rememberLazyListState(initialFirstVisibleItemIndex = p.index.coerceAtLeast(0))
    val scope = rememberCoroutineScope()
    val drag = remember { QueueDrag(state, scope) { from, to -> p.move(from, to) } }
    val haptic = LocalHapticFeedback.current
    // While a song is lifted near an edge, the list scrolls under it.
    val holding = drag.index != null
    LaunchedEffect(holding) {
        while (holding) {
            val by = drag.edgeScroll()
            if (by != 0f) {
                state.scrollBy(by)
                drag.drag(0f)
            }
            withFrameNanos { }
        }
    }
    val songs = p.queue.toList()
    // Why each song RyM picked is there (not the ones added by hand), worked out off the screen's thread.
    val ctx = LocalContext.current
    val seed = p.current
    val pickedFrom = p.index + 1 + p.added
    val reasons by androidx.compose.runtime.produceState(emptyList<String>(), songs, seed) {
        value = if (seed == null) emptyList() else kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            com.rymplayer.data.RamPoints.reasons(ctx, songs, seed, vm.liked.toSet())
        }
    }
    // Keys that follow each row when it moves (a song can be in the queue twice).
    val keys = remember(songs) {
        val seen = HashMap<String, Int>()
        songs.map { t -> val n = seen[t.videoId] ?: 0; seen[t.videoId] = n + 1; "${t.videoId}#$n" }
    }
    var naming by remember { mutableStateOf(false) }
    if (naming) NewPlaylist({ naming = false }) { vm.saveQueue(it); naming = false }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Hold a song for 2 seconds, then drag it to move it"), color = Dim, fontSize = 12.sp, modifier = Modifier.weight(1f))
            // Up next as a playlist of the account (signed in).
            if (vm.signedIn == true && vm.api.signedIn) {
                androidx.compose.material3.TextButton({ naming = true }) { Text(tr("Save as playlist"), color = Color.White, fontSize = 13.sp) }
            }
        }
        LazyColumn(
            state = state,
            modifier = Modifier.fillMaxSize().pointerInput(drag) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    // Null when the time ran out with the finger still down and still: a hold.
                    val notHeld = withTimeoutOrNull(HOLD_MS) {
                        while (true) {
                            val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
                            if (c == null || !c.pressed || c.isConsumed || (c.position - down.position).getDistance() > viewConfiguration.touchSlop) break
                        }
                        true
                    }
                    if (notHeld != null || !drag.start(down.position)) return@awaitEachGesture
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    // The lifted song takes every move before the list (no scrolling) and the row
                    // (no tap on release) see it.
                    try {
                        while (true) {
                            val c = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                            val by = c.positionChangeIgnoreConsumed().y
                            c.consume()
                            if (!c.pressed) break
                            drag.drag(by)
                        }
                    } finally {
                        drag.end()
                    }
                }
            },
        ) {
            itemsIndexed(songs, key = { i, _ -> keys[i] }) { i, t ->
                val lifted = drag.index == i
                val pop by animateFloatAsState(if (lifted) 1.04f else 1f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium), label = "pop")
                val raise by animateDpAsState(if (lifted) 12.dp else 0.dp, label = "raise")
                val shade by animateColorAsState(if (lifted) LiftedRow else Color.Transparent, label = "shade")
                val place = when {
                    lifted -> Modifier.zIndex(1f).graphicsLayer { translationY = drag.offset }
                    i == drag.dropped -> Modifier.zIndex(1f).graphicsLayer { translationY = drag.settle.value }
                    else -> Modifier.animateItem(fadeInSpec = null, fadeOutSpec = null)
                }
                Box(
                    place.graphicsLayer { scaleX = pop; scaleY = pop; alpha = if (i < p.index && !lifted) 0.5f else 1f }
                        .shadow(raise, RoundedCornerShape(10.dp), clip = false)
                        .background(shade, RoundedCornerShape(10.dp)),
                ) {
                    SongRow(vm, t, i == p.index, { p.play(i) }, queueIndex = i, menuOnHold = false, why = if (i >= pickedFrom) reasons.getOrNull(i).orEmpty() else "")
                }
            }
        }
    }
}

/** Speed and pitch: two sliders and the quick picks (Normal, Nightcore, Slowed). */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun SpeedSheet(vm: AppViewModel, onDismiss: () -> Unit) {
    androidx.compose.material3.ModalBottomSheet(onDismissRequest = onDismiss, containerColor = AppColorsSheet) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 22.dp, vertical = 8.dp)) {
            Text(tr("Speed and pitch"), fontSize = 18.sp, fontWeight = FontWeight.Bold)
            Spacer(Modifier.height(12.dp))
            Text("${tr("Speed")}: ${fmt("%.2f", vm.sound.speed)}x", color = Dim)
            Ltr {
                Slider(vm.sound.speed, { vm.changeSound(vm.sound.copy(speed = (it * 20).roundToInt() / 20f)) }, valueRange = 0.5f..2f)
            }
            Text("${tr("Pitch")}: ${fmt("%.2f", vm.sound.pitch)}", color = Dim)
            Ltr {
                Slider(vm.sound.pitch, { vm.changeSound(vm.sound.copy(pitch = (it * 20).roundToInt() / 20f)) }, valueRange = 0.5f..2f)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (m in com.rymplayer.playback.Sound.MODES) {
                    androidx.compose.material3.FilterChip(
                        vm.sound.modeName == m.name,
                        { vm.changeSound(vm.sound.copy(speed = m.speed, pitch = m.pitch, reverb = m.reverb)) },
                        { Text(tr(m.name)) },
                    )
                }
            }
            // Smart automix on or off, from the player too.
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().padding(top = 14.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(tr("Smart Automix"), fontWeight = FontWeight.SemiBold)
                    Text(tr("Songs blend like a DJ mix"), color = Dim, fontSize = 13.sp)
                }
                androidx.compose.material3.Switch(vm.sound.automix, { vm.changeSound(vm.sound.copy(automix = it)) })
            }
            // Skip silence too (the quiet starts and ends of songs, in mixes as well).
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().padding(top = 10.dp)) {
                Column(Modifier.weight(1f)) {
                    Text(tr("Skip silence"), fontWeight = FontWeight.SemiBold)
                    Text(tr("Silent parts at the start and end of songs are skipped"), color = Dim, fontSize = 13.sp)
                }
                androidx.compose.material3.Switch(vm.sound.skipSilence, { vm.changeSound(vm.sound.copy(skipSilence = it)) })
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

/** The sleep timer: 15, 30, 45, 60 minutes, the end of the song, or off; the last 10 seconds fade out. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun SleepSheet(vm: AppViewModel, onDismiss: () -> Unit) {
    androidx.compose.material3.ModalBottomSheet(onDismissRequest = onDismiss, containerColor = AppColorsSheet) {
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Text(tr("Sleep timer"), fontSize = 18.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(horizontal = 22.dp, vertical = 8.dp))
            val choices = listOf(15, 30, 45, 60).map { countOf(it, "minutes") to it as Int? } + listOf(tr("End of this song") to null, tr("Off") to 0)
            for ((text, minutes) in choices) {
                Text(text, fontSize = 16.sp, modifier = Modifier.fillMaxWidth().clickable { vm.setSleep(minutes); onDismiss() }.padding(horizontal = 22.dp, vertical = 14.dp))
            }
        }
    }
}

/**
 * The floating lyrics: the sung line in a pill over the app (drag it anywhere); it changes only
 * when the line does.
 */
@Composable
fun LyricsPill(vm: AppViewModel) {
    val l = vm.lyrics ?: return
    val line = vm.lyricLine?.let { l.synced.getOrNull(it)?.second } ?: return
    var offset by remember { mutableStateOf(androidx.compose.ui.geometry.Offset(0f, 0f)) }
    Box(Modifier.fillMaxSize().statusBarsPadding().padding(top = 8.dp), contentAlignment = Alignment.TopCenter) {
        Text(
            line.ifEmpty { "♪" },
            color = Color.White,
            fontWeight = FontWeight.Bold,
            fontSize = 15.sp,
            textAlign = TextAlign.Center,
            maxLines = 2,
            modifier = Modifier
                .graphicsLayer { translationX = offset.x; translationY = offset.y }
                .pointerInput(Unit) { detectDragGestures { _, d -> offset += d } }
                .padding(horizontal = 24.dp)
                .clip(RoundedCornerShape(22.dp))
                .background(Color.Black.copy(alpha = 0.72f))
                .padding(horizontal = 18.dp, vertical = 10.dp),
        )
    }
}
