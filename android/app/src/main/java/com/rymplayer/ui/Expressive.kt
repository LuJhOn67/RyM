package com.rymplayer.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyHorizontalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rymplayer.AppViewModel
import com.rymplayer.I18n
import com.rymplayer.MenuFor
import com.rymplayer.Screen
import com.rymplayer.countOf
import com.rymplayer.data.Playlist
import com.rymplayer.data.Recent
import com.rymplayer.data.Track
import com.rymplayer.tr
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// RyM Expressive: RyM Material's colors with rounder, bolder shapes. Everything here reads the
// colors from MaterialTheme, so it follows the wallpaper, the cover or the picked color.

/** RyM Expressive is on (set by the view model), for parts drawn without it at hand. */
var expressiveUi by androidx.compose.runtime.mutableStateOf(false)

/** The tab bar: a floating pill, the chosen tab's icon in a tinted pill of its own. */
@Composable
fun ExpressiveTabBar(vm: AppViewModel, tabs: List<Triple<Screen, String, ImageVector>>, glassTint: Color?) {
    val scheme = MaterialTheme.colorScheme
    Box(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 28.dp, vertical = 10.dp), contentAlignment = Alignment.Center) {
        Row(
            Modifier.shadow(12.dp, CircleShape)
                // Liquid Glass on a dark scheme: dark glass; on a light one, a light pill you can see through a little.
                .then(
                    when {
                        glassTint != null && scheme.surface.luminance() < 0.5f -> Modifier.liquidGlass(CircleShape, glassTint)
                        glassTint != null -> Modifier.clip(CircleShape).background(scheme.surfaceContainerHigh.copy(alpha = 0.88f))
                        else -> Modifier.clip(CircleShape).background(scheme.surfaceContainerHigh)
                    },
                )
                .padding(6.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for ((screen, label, icon) in tabs) {
                val on = vm.tab == screen && vm.stack.isEmpty()
                val bg by animateColorAsState(if (on) scheme.secondaryContainer else Color.Transparent, tween(250), label = "tab")
                val w by animateDpAsState(if (on) 84.dp else 60.dp, tween(250), label = "tabWidth")
                Box(
                    Modifier.width(w).height(48.dp).clip(CircleShape).background(bg).clickable { vm.selectTab(screen) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icon, label, tint = if (on) scheme.onSecondaryContainer else scheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** A section's name, with a round arrow button that opens all of it. */
@Composable
fun ExpressiveHeader(title: String, onMore: (() -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 18.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, Modifier.weight(1f), fontSize = 24.sp, fontWeight = FontWeight.Medium, color = MaterialTheme.colorScheme.onSurface)
        if (onMore != null) RoundArrow(onMore)
    }
}

@Composable
private fun RoundArrow(onClick: () -> Unit) {
    Box(
        Modifier.size(width = 52.dp, height = 40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainerHighest).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.AutoMirrored.Filled.ArrowForward, tr("More"), tint = MaterialTheme.colorScheme.onSurface)
    }
}

/** A page's big title in the theme's color, with room for buttons at its end. */
@Composable
fun ExpressiveTitle(text: String, trailing: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 14.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f), fontSize = 42.sp, fontWeight = FontWeight.Medium, color = MaterialTheme.colorScheme.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        trailing()
    }
}

/** Home's top: the songs played lately as tinted pills (three rows, sideways), then the week. */
@Composable
fun ExpressiveHomeTop(vm: AppViewModel) {
    val ctx = LocalContext.current
    val recent by produceState(emptyList<Track>(), vm.player.current?.videoId) {
        value = withContext(Dispatchers.IO) { Recent.tracks(ctx).take(24) }
    }
    if (recent.isNotEmpty()) {
        ExpressiveHeader(tr("Jump back in"), if (vm.api.signedIn) ({ vm.open(Screen.Songs(Screen.Kind.History, "history", tr("History"))) }) else null)
        LazyHorizontalGrid(
            GridCells.Fixed(3),
            Modifier.fillMaxWidth().height(60.dp * 3 + 8.dp * 2),
            contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(recent, key = { it.videoId }) { t -> RecentPill(vm, t) }
        }
    }
    WeekCard(vm)
}

/** A song played lately: a pill tinted by its cover, the cover round at its start. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun RecentPill(vm: AppViewModel, t: Track) {
    val scheme = MaterialTheme.colorScheme
    val tint = lerp(scheme.surfaceContainerHighest, coverColor(t.thumb), 0.3f)
    Row(
        Modifier.width(188.dp).height(60.dp).clip(CircleShape).background(tint)
            .combinedClickable(onClick = { vm.playRadio(t) }, onLongClick = { vm.menu = MenuFor(t) })
            .padding(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(t.thumb, 48.dp, 144, 24.dp)
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f).padding(end = 10.dp)) {
            Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, color = scheme.onSurface)
            Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 13.sp, color = scheme.onSurfaceVariant)
        }
    }
}

/** Hours and minutes, short: "5 h 54 min" (Arabic «5 س 54 د»). */
private fun hoursMinutes(ms: Long): String {
    val m = ms / 60_000
    return if (m >= 60) "${m / 60} ${tr("h")} ${m % 60} ${tr("min")}" else "$m ${tr("min")}"
}

/** The week's listening: the time, the plays, the top song and a bar for each day. */
@Composable
private fun WeekCard(vm: AppViewModel) {
    val ctx = LocalContext.current
    val data by produceState<Pair<Recent.Week, Recent.Recap>?>(null, vm.player.current?.videoId) {
        value = withContext(Dispatchers.IO) { Recent.week(ctx) to Recent.recap(ctx) }
    }
    val (week, recap) = data ?: return
    val scheme = MaterialTheme.colorScheme
    val total = week.days.sumOf { it.second }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp).clip(RoundedCornerShape(28.dp)).background(scheme.surfaceContainer)) {
        Row(
            Modifier.fillMaxWidth().background(scheme.surfaceContainerHigh).clickable { vm.recapOpen = true }.padding(start = 20.dp, end = 12.dp, top = 14.dp, bottom = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(tr("Listening stats"), fontSize = 18.sp, fontWeight = FontWeight.Medium, color = scheme.onSurface)
                Text(tr("Last 7 days"), fontSize = 13.sp, color = scheme.onSurfaceVariant)
            }
            RoundArrow { vm.recapOpen = true }
        }
        Column(Modifier.padding(20.dp)) {
            Text(hoursMinutes(total), fontSize = 34.sp, fontWeight = FontWeight.Bold, color = scheme.onSurface)
            Spacer(Modifier.height(12.dp))
            Row {
                Fact(tr("Total plays"), "${week.plays}", Modifier.weight(1f))
                Fact(tr("Average a day"), hoursMinutes(total / 7), Modifier.weight(1f))
            }
            recap.topSongs.firstOrNull()?.let { (t, n) ->
                Spacer(Modifier.height(14.dp))
                Text(tr("Top song"), fontSize = 13.sp, color = scheme.onSurfaceVariant)
                Text(t.title, fontSize = 18.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, color = scheme.onSurface)
                Text("${t.artist} · ${countOf(n, "plays")}", fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, color = scheme.onSurfaceVariant)
            }
            Spacer(Modifier.height(18.dp))
            WeekBars(week.days)
        }
    }
}

@Composable
private fun Fact(label: String, value: String, modifier: Modifier) {
    Column(modifier) {
        Text(label, fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, fontSize = 20.sp, fontWeight = FontWeight.Medium, color = MaterialTheme.colorScheme.onSurface)
    }
}

/** A rounded bar for each of the 7 days, today's in the theme's color, the day's letter under it. */
@Composable
private fun WeekBars(days: List<Pair<String, Long>>) {
    val scheme = MaterialTheme.colorScheme
    val top = days.maxOf { it.second }.coerceAtLeast(1L)
    val parse = remember { java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US) }
    val letter = remember(I18n.arabic) { java.text.SimpleDateFormat("EEEEE", I18n.dateLocale()) }
    Row(Modifier.fillMaxWidth().height(112.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.Bottom) {
        days.forEachIndexed { i, (d, ms) ->
            val today = i == days.lastIndex
            val frac by animateFloatAsState(ms.toFloat() / top, tween(700), label = "bar")
            val name = remember(d, I18n.arabic) { runCatching { letter.format(parse.parse(d)!!) }.getOrDefault("") }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.width(30.dp).height(12.dp + 74.dp * frac).clip(CircleShape).background(if (today) scheme.primary else scheme.secondaryContainer))
                Spacer(Modifier.height(6.dp))
                Text(name, fontSize = 11.sp, color = if (today) scheme.primary else scheme.onSurfaceVariant)
            }
        }
    }
}

/** A song on a shelf: a rounded card tinted by its cover. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun ExpressiveCard(vm: AppViewModel, t: Track) {
    val scheme = MaterialTheme.colorScheme
    val hold: (() -> Unit)? = if (t.link == null) ({ vm.menu = MenuFor(t) }) else null
    Column(
        Modifier.width(156.dp).clip(RoundedCornerShape(24.dp)).background(lerp(scheme.surfaceContainerHigh, coverColor(t.thumb), 0.18f))
            .combinedClickable(onClick = { vm.openLink(t) }, onLongClick = hold)
            .padding(8.dp),
    ) {
        Cover(t.thumb, 140.dp, 360, 18.dp)
        Spacer(Modifier.height(8.dp))
        Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold, fontSize = 15.sp, color = scheme.onSurface, modifier = Modifier.padding(horizontal = 4.dp))
        Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = scheme.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp, end = 4.dp, bottom = 4.dp))
    }
}

/** A Library row as a tonal card: its icon in a rounded square, the words beside it. */
@Composable
fun ExpressiveRow(title: String, sub: String, brush: Brush, icon: ImageVector, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp).clip(RoundedCornerShape(24.dp)).background(scheme.surfaceContainer)
            .clickable(onClick = onClick).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(52.dp).clip(RoundedCornerShape(16.dp)).background(brush), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = Color.White)
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, fontWeight = FontWeight.SemiBold, color = scheme.onSurface)
            if (sub.isNotEmpty()) Text(sub, fontSize = 13.sp, color = scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Playlists two to a row: each cover fading into its own color, the name on it. */
@Composable
fun ExpressivePlaylistPair(row: List<Playlist>, open: (Playlist) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 5.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        for (p in row) PlaylistTile(p, Modifier.weight(1f)) { open(p) }
        if (row.size == 1) Spacer(Modifier.weight(1f))
    }
}

@Composable
private fun PlaylistTile(p: Playlist, modifier: Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val bg = lerp(scheme.surfaceContainerHigh, coverColor(p.thumb), 0.4f)
    Column(modifier.clip(RoundedCornerShape(24.dp)).background(bg).clickable(onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f)) {
            coil.compose.AsyncImage(com.rymplayer.data.thumbSized(p.thumb, 360), null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.55f to Color.Transparent, 1f to bg)))
        }
        Text(
            p.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold, fontSize = 17.sp, color = scheme.onSurface,
            modifier = Modifier.padding(start = 14.dp, end = 14.dp, bottom = 12.dp),
        )
    }
}
