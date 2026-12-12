package com.rymplayer.ui

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import kotlinx.coroutines.launch
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.Forum
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.MicOff
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Translate
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.DarkMode
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material.icons.filled.NewReleases
import androidx.compose.material.icons.filled.SystemUpdate
import androidx.compose.material.icons.filled.AutoAwesome
import kotlin.math.roundToInt
import androidx.compose.material.icons.filled.Equalizer
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.ContentCut
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Login
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Extension
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.NewReleases
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Science
import androidx.compose.material.icons.filled.SettingsEthernet
import androidx.compose.material.icons.filled.Storefront
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.ViewModule
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rymplayer.AppViewModel
import com.rymplayer.I18n
import com.rymplayer.data.Plugins
import com.rymplayer.data.Updates
import com.rymplayer.tr
import com.rymplayer.Ltr
import com.rymplayer.countOf

private val Page: Color @Composable get() = MaterialTheme.colorScheme.background
private val CardColor: Color
    @androidx.compose.runtime.Composable get() = if (com.rymplayer.ui.liquidMode == 2) Color.Transparent else if (com.rymplayer.ui.themeMaterial) MaterialTheme.colorScheme.surfaceContainerHigh else if (themeBg == null) Color(0xFF17171B) else MaterialTheme.colorScheme.surfaceVariant

/** A page's top bar: back arrow and title. */
@Composable
private fun TopBar(title: String, onBack: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null, tint = MaterialTheme.colorScheme.onBackground) }
        Text(title, fontSize = 22.sp, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onBackground)
    }
}

/** A titled group of settings on its own card. */
@Composable
private fun Section(title: String, content: @Composable () -> Unit) {
    Text(
        title.uppercase(), color = MaterialTheme.colorScheme.primary, fontSize = 12.sp, fontWeight = FontWeight.Bold,
        modifier = Modifier.padding(start = 28.dp, top = 22.dp, bottom = 8.dp),
    )
    Card(
        // Full Liquid Glass: the cards are glass too.
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).then(if (com.rymplayer.ui.liquidMode == 2) Modifier.liquidGlass(themeShape(18.dp)) else Modifier),
        shape = themeShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = CardColor),
    ) { Column { content() } }
}

private val itemColors @Composable get() = ListItemDefaults.colors(
    containerColor = Color.Transparent,
    headlineColor = MaterialTheme.colorScheme.onBackground,
    // A color theme's own second color (the grey can't be read on the light ones).
    supportingColor = if (themeBg == null) Dim else MaterialTheme.colorScheme.onSurfaceVariant,
    leadingIconColor = MaterialTheme.colorScheme.primary,
    trailingIconColor = if (themeBg == null) Dim else MaterialTheme.colorScheme.onSurfaceVariant,
)

/** One setting: icon, title, a line about it, and an on/off switch. */
@Composable
private fun SwitchRow(icon: ImageVector, title: String, about: String, on: Boolean, onChange: () -> Unit) {
    ListItem(
        headlineContent = { Text(title, fontWeight = FontWeight.SemiBold) },
        supportingContent = { Text(about, fontSize = 13.sp) },
        leadingContent = { Icon(icon, null) },
        trailingContent = { Switch(on, { onChange() }) },
        colors = itemColors,
        modifier = Modifier.clickable(onClick = onChange),
    )
}

/** One setting that shows its value and changes (or opens something) on tap. */
/** A calendar to pick the reset day; "Clear" takes the day away. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun ResetDatePicker(current: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val start = runCatching { java.time.LocalDate.parse(current) }.getOrNull() ?: java.time.LocalDate.now().plusDays(7)
    val state = androidx.compose.material3.rememberDatePickerState(initialSelectedDateMillis = start.atStartOfDay(java.time.ZoneOffset.UTC).toInstant().toEpochMilli())
    androidx.compose.material3.DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            androidx.compose.material3.TextButton({
                val ms = state.selectedDateMillis
                if (ms != null) onPick(java.time.Instant.ofEpochMilli(ms).atZone(java.time.ZoneOffset.UTC).toLocalDate().toString()) else onDismiss()
            }) { androidx.compose.material3.Text(tr("OK")) }
        },
        dismissButton = { androidx.compose.material3.TextButton({ onPick("") }) { androidx.compose.material3.Text(tr("Clear")) } },
    ) { androidx.compose.material3.DatePicker(state) }
}

@Composable
private fun TapRow(icon: ImageVector, title: String, about: String, value: String = "", onPrev: (() -> Unit)? = null, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(title, fontWeight = FontWeight.SemiBold) },
        supportingContent = if (about.isNotEmpty()) ({ Text(about, fontSize = 13.sp) }) else null,
        leadingContent = { Icon(icon, null) },
        trailingContent = when {
            value.isEmpty() -> null
            // A setting with steps: ‹ value › like the PC (tapping the row still moves forward).
            onPrev != null -> ({
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onPrev, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(36.dp)) { Text("‹", fontSize = 22.sp, fontWeight = FontWeight.Bold) }
                    Text(value, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold)
                    TextButton(onClick, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(36.dp)) { Text("›", fontSize = 22.sp, fontWeight = FontWeight.Bold) }
                }
            })
            else -> ({ Text(value, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold) })
        },
        colors = itemColors,
        modifier = Modifier.clickable(onClick = onClick),
    )
}

/** Resetting RaM points: ‹ what › (all, or the negative only) and the Reset button. */
@Composable
private fun ResetRow(about: String, what: String, onSwitch: () -> Unit, onReset: () -> Unit) {
    ListItem(
        headlineContent = { Text(tr("Reset points"), fontWeight = FontWeight.SemiBold) },
        supportingContent = { Text(about, fontSize = 13.sp) },
        leadingContent = { Icon(Icons.Default.AutoAwesome, null) },
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TextButton(onSwitch, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(32.dp)) { Text("‹", fontSize = 22.sp, fontWeight = FontWeight.Bold) }
                Text(what, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold)
                TextButton(onSwitch, contentPadding = PaddingValues(0.dp), modifier = Modifier.size(32.dp)) { Text("›", fontSize = 22.sp, fontWeight = FontWeight.Bold) }
                androidx.compose.material3.FilledTonalButton(onReset, contentPadding = PaddingValues(horizontal = 12.dp)) { Text(tr("Reset")) }
            }
        },
        colors = itemColors,
    )
}

@Composable
private fun Divider() = HorizontalDivider(Modifier.padding(start = 56.dp), color = MaterialTheme.colorScheme.onBackground.copy(alpha = 0.06f))

/** Settings, in sections: general, playback and quality, extensions, updates, about, account. */
@Composable
fun SettingsPage(vm: AppViewModel) {
    val ctx = LocalContext.current
    fun open(url: String) = runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
    Column(Modifier.fillMaxSize().background(Page).statusBarsPadding().navigationBarsPadding()) {
        TopBar(tr("Settings")) { vm.settingsOpen = false }
        var overlayOk by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(android.provider.Settings.canDrawOverlays(ctx)) }
        fun notesAllowed() = android.os.Build.VERSION.SDK_INT < 33 ||
            androidx.core.content.ContextCompat.checkSelfPermission(ctx, android.Manifest.permission.POST_NOTIFICATIONS) == android.content.pm.PackageManager.PERMISSION_GRANTED
        var notesOk by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(notesAllowed()) }
        androidx.lifecycle.compose.LifecycleResumeEffect(Unit) {
            overlayOk = android.provider.Settings.canDrawOverlays(ctx)
            notesOk = notesAllowed()
            onPauseOrDispose { }
        }
        val askNotes = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { notesOk = it }
        fun notificationSettings() = runCatching {
            ctx.startActivity(Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, ctx.packageName))
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 32.dp)) {
            // The signed-in account: picture, name and @handle.
            vm.account?.let { a ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Avatar(a, 56.dp)
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text(a.name, fontSize = 18.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        if (a.handle.isNotBlank()) Text(a.handle, color = Dim, fontSize = 14.sp, maxLines = 1)
                    }
                }
            }
            Section(tr("General")) {
                TapRow(Icons.Default.Language, tr("Language"), tr("The words in the app"), if (I18n.arabic) "العربية" else "English") { vm.toggleArabic() }
                // Phones that save battery hard stop music in the background unless the app is let off.
                val power = ctx.getSystemService(android.os.PowerManager::class.java)
                val free = power?.isIgnoringBatteryOptimizations(ctx.packageName) == true
                SwitchRow(
                    Icons.Default.Headphones, tr("Ask when headphones connect"),
                    if (vm.headphonesPrompt && !notesOk) tr("Needs notifications, which are off for RyM · tap to allow")
                    else tr("Headphones or Bluetooth with nothing playing: go on with your last songs, or a Road Radio mix"),
                    vm.headphonesPrompt && notesOk,
                ) {
                    when {
                        !vm.headphonesPrompt -> {
                            vm.toggleHeadphonesPrompt()
                            if (!notesOk) askNotes.launch(android.Manifest.permission.POST_NOTIFICATIONS)
                        }
                        !notesOk -> notificationSettings()
                        else -> vm.toggleHeadphonesPrompt()
                    }
                }
                TapRow(Icons.Default.Bedtime, tr("Keep playing with the screen off"), tr("Lets RyM off battery saving, so the phone doesn't stop the music when it's locked"), tr(if (free) "On" else "Off")) {
                    val intent = if (!free) Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${ctx.packageName}"))
                        // Already let off: the app's own page, for the phone's "background activity" switch.
                        else Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${ctx.packageName}"))
                    runCatching { ctx.startActivity(intent) }
                }
            }
            Section(tr("Playback and quality")) {
                TapRow(
                    Icons.Default.SettingsEthernet, tr("Audio source"),
                    tr("InnerTube + yt-dlp: fast, and yt-dlp takes over when YouTube refuses. yt-dlp: slower start, Premium gets 256 kbps. InnerTube: straight from YouTube only · tap to change"),
                    listOf("InnerTube + yt-dlp", "yt-dlp", "InnerTube")[vm.audioSource.coerceIn(0, 2)],
                ) { vm.cycleSource() }
                Divider()
                SwitchRow(Icons.Default.Download, tr("Best download quality"), tr("yt-dlp with your account, 256 kbps for Premium, slower"), vm.downloadBest) { vm.toggleDownloadQuality() }
                Divider()
                TapRow(Icons.Default.SettingsEthernet, tr("Download connections"), tr("How many at once (1-16); more use more of your line · tap to change"), "${vm.connections}") { vm.nextConnections() }
                Divider()
                TapRow(
                    Icons.Default.ViewModule, tr("Download piece size"),
                    if (vm.pieceMb == 0) tr("No fixed size: the song is split evenly over the connections") else "${tr("Each connection fetches")} ${vm.pieceMb} MB ${tr("at a time · tap to change")}",
                    if (vm.pieceMb == 0) tr("Open") else "${vm.pieceMb} MB",
                ) { vm.nextPieceSize() }
                Divider()
                SwitchRow(Icons.Default.Tune, tr("Skip non-music parts"), tr("SponsorBlock: a music video's intro, talk and outro are skipped"), vm.player.skipNonMusic) { vm.player.toggleSkipNonMusic() }
                if (com.rymplayer.playback.Vlc.installed(ctx)) {
                    Divider()
                    SwitchRow(Icons.Default.PlayArrow, tr("Play songs in VLC"), tr("Each song opens in VLC instead of the built-in player"), vm.playInVlc) { vm.togglePlayInVlc() }
                }
            }
            Section(tr("Lyrics")) {
                // In Arabic every song not in Arabic gets Arabic under its lines; in English, Japanese songs get English.
                SwitchRow(
                    Icons.Default.Translate, tr("Translate lyrics"),
                    if (com.rymplayer.I18n.arabic) tr("Arabic in small letters under each line of songs in other languages (also the Translation button above the lyrics)")
                    else tr("English in small letters under each line: the lyrics site's own translation, else a machine translation"),
                    vm.translateLyrics,
                ) { vm.toggleTranslateLyrics() }
                SwitchRow(Icons.Default.Translate, tr("Romaji"), tr("Japanese lines in Latin letters under them"), vm.romajiLyrics) { vm.toggleRomajiLyrics() }
            }
            Section(tr("Devices")) {
                SwitchRow(Icons.Default.Devices, "Seamless Music", tr("Music moves between this phone and RyM on your PC (same Wi-Fi and Google account): to the PC when it's idle, and here when this phone is idle"), vm.crossEars) { vm.toggleCrossEars() }
                // What the link sees, to tell where it breaks: signed in here, and the PC heard last.
                if (vm.crossEars) {
                    val heard = vm.player.pc
                    val status = when {
                        com.rymplayer.playback.Link.account == null -> tr("Not sending: sign in here with the same Google account as the PC")
                        heard == null -> tr("Sending · no PC heard yet (same Wi-Fi? no VPN on either? RyM open on the PC?)")
                        else -> "${tr("Heard")}: ${heard.device.ifEmpty { "PC" }} (${heard.ip}) · ${com.rymplayer.I18n.secondsAgo((System.currentTimeMillis() - heard.at) / 1000)}"
                    }
                    Text(status, color = Dim, fontSize = 13.sp, modifier = Modifier.padding(start = 64.dp, end = 20.dp, bottom = 8.dp))
                    // The PC on another network (another Wi-Fi or router): its address, typed here.
                    var editAddress by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                    TapRow(Icons.Default.Devices, tr("PC address"), tr("Only when the PC is on another network (another Wi-Fi or router) · RyM on the PC shows it in Settings > Devices"), vm.pcAddress.ifEmpty { tr("None") }) { editAddress = true }
                    if (editAddress) {
                        var typed by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(vm.pcAddress) }
                        androidx.compose.material3.AlertDialog(
                            onDismissRequest = { editAddress = false },
                            title = { Text(tr("PC address")) },
                            text = {
                                OutlinedTextField(
                                    typed, { typed = it }, singleLine = true, placeholder = { Text("192.168.100.3") },
                                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = androidx.compose.ui.text.input.KeyboardType.Uri),
                                )
                            },
                            confirmButton = { TextButton({ vm.choosePcAddress(typed); editAddress = false }) { Text(tr("Save")) } },
                            dismissButton = { TextButton({ vm.choosePcAddress(""); editAddress = false }) { Text(tr("Clear")) } },
                        )
                    }
                }
            }
            Section(tr("Suggestions (RaM points)")) {
                TapRow(Icons.Default.Tune, tr("Familiar or new"), tr("Up next: songs you like, or songs you haven't heard"), com.rymplayer.data.RamPoints.discoveryLabel(vm.discovery), onPrev = { vm.cycleDiscovery(-1) }) { vm.cycleDiscovery() }
                TapRow(Icons.Default.Tune, tr("Only this kind"), tr("For you shows only this kind (a Muharram, say) · tap to change"), vm.onlyKind?.let { tr(it.title) } ?: tr("Every kind heard"), onPrev = { vm.cycleOnlyKind(-1) }) { vm.cycleOnlyKind() }
                androidx.compose.runtime.LaunchedEffect(Unit) { vm.refreshRamSummary() }
                val sum = vm.ramSummary
                val about = if (sum.tracked == 0) tr("Nothing learned yet") else
                    "${countOf(sum.tracked, "songs")} ${tr("with points")}" + if (sum.topArtists.isEmpty()) "" else " · ${tr("Top artists")}: ${sum.topArtists.joinToString(", ")}"
                var askReset by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                // What to reset, ‹ all · negative only ›, then the button.
                var resetNegative by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                ResetRow(
                    if (resetNegative) tr("Skipped songs come back; your favorites stay") else about,
                    if (resetNegative) tr("Negative only") else tr("All"),
                    { resetNegative = !resetNegative },
                ) { if (resetNegative) vm.resetNegativePoints() else askReset = true }
                // RaM points to a file and back (Android's own save and open windows).
                val savePoints = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.CreateDocument("text/plain")) { uri -> uri?.let(vm::exportPoints) }
                val openPoints = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri -> uri?.let(vm::importPoints) }
                TapRow(Icons.Default.Tune, tr("Save points to a file"), tr("Your RaM points as a file: keep it, or open it in RyM on another device"), tr("Save")) { savePoints.launch("RyM RaM points.txt") }
                TapRow(Icons.Default.Tune, tr("Add points from a file"), tr("A RaM points file from RyM (PC or phone): for each song the newer play wins"), tr("Open")) { openPoints.launch(arrayOf("text/plain", "*/*")) }
                var pickDate by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                TapRow(Icons.Default.Tune, tr("Reset on a date"), tr("On that day all points go back to 0 · tap to pick"), vm.ramResetDate.ifEmpty { tr("None") }) { pickDate = true }
                if (pickDate) ResetDatePicker(vm.ramResetDate, { pickDate = false }) { vm.chooseResetDate(it); pickDate = false }
                var askWeekly by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                SwitchRow(Icons.Default.Tune, tr("Weekly reset"), tr("Every 7 days all points go back to 0 (off unless you turn it on)"), vm.ramWeeklyReset) {
                    if (vm.ramWeeklyReset) vm.chooseWeeklyReset(false) else askWeekly = true
                }
                if (askWeekly) {
                    androidx.compose.material3.AlertDialog(
                        onDismissRequest = { askWeekly = false },
                        title = { androidx.compose.material3.Text(tr("Turn on the weekly reset?")) },
                        text = { androidx.compose.material3.Text(tr("Every 7 days, all the points RyM learned from what you play go back to 0, and the suggestions start learning again from scratch. Your likes, playlists and history stay. You can still reset by hand or pick a date instead.")) },
                        confirmButton = { androidx.compose.material3.TextButton({ askWeekly = false; vm.chooseWeeklyReset(true) }) { androidx.compose.material3.Text(tr("Turn on")) } },
                        dismissButton = { androidx.compose.material3.TextButton({ askWeekly = false }) { androidx.compose.material3.Text(tr("Cancel")) } },
                    )
                }
                if (askReset) {
                    androidx.compose.material3.AlertDialog(
                        onDismissRequest = { askReset = false },
                        title = { androidx.compose.material3.Text(tr("Reset all points")) },
                        text = { androidx.compose.material3.Text(tr("Every song and artist goes back to 0. Kinds and hidden songs stay.")) },
                        confirmButton = { androidx.compose.material3.TextButton({ askReset = false; vm.resetAllPoints() }) { androidx.compose.material3.Text(tr("Reset all")) } },
                        dismissButton = { androidx.compose.material3.TextButton({ askReset = false }) { androidx.compose.material3.Text(tr("Cancel")) } },
                    )
                }
            }
            Section(tr("Network & Parsers")) {
                SwitchRow(Icons.Default.Sync, tr("Data saver"), tr("On mobile data songs come at about 70 kbps; full quality on Wi-Fi"), vm.dataSaver) { vm.toggleDataSaver() }
                SwitchRow(Icons.Default.Sync, tr("Download on Wi-Fi only"), tr("Downloads wait for Wi-Fi instead of using mobile data"), vm.wifiDownloads) { vm.toggleWifiDownloads() }
                SwitchRow(Icons.Default.Sync, tr("Smart downloads"), tr("On Wi-Fi and charging, your top songs by RaM points are saved by themselves, to play without the internet"), vm.smartDownloads) { vm.toggleSmartDownloads() }
                if (vm.smartDownloads) {
                    TapRow(Icons.Default.Sync, tr("How many top songs"), "", vm.smartCount.toString(), onPrev = { vm.cycleSmartCount(-1) }) { vm.cycleSmartCount() }
                }
                Divider()
                TapRow(Icons.Default.Search, tr("Song finder"), tr("Search, radio and mixes; the built-in one is the rollback if a YouTube change breaks ytmusicapi") + " · " + tr("tap to change"), tr(vm.musicEngine.label), onPrev = { vm.cycleEngine(-1) }) { vm.cycleEngine() }
                Divider()
                val why = com.rymplayer.data.YtMusicApi.lastFailure
                TapRow(Icons.Default.Sync, tr("Update parsers"), vm.parsersStatus.ifEmpty { why?.let { "${tr("Last fallback")}: $it" } ?: tr("yt-dlp and ytmusicapi to their newest, saved answers cleared") }, tr("Update")) { vm.updateParsers() }
            }
            Section("yt-dlp") {
                SwitchRow(Icons.Default.NewReleases, tr("Nightly builds"), tr("The newest yt-dlp every day (fixes come sooner)"), vm.ytdlpNightly) { vm.toggleYtdlpNightly() }
                Divider()
                TapRow(Icons.Default.SystemUpdate, tr("Update yt-dlp"), vm.ytdlpStatus.ifEmpty { tr("yt-dlp finds songs YouTube refuses, and downloads") }, tr("Update")) { vm.updateYtDlp() }
            }
            Section(tr("Long talks")) {
                // Over 20 minutes: they go on from where they stopped, at their own speed.
                TapRow(Icons.Default.SystemUpdate, tr("Long talks' speed"), tr("Talks over 20 minutes go on from where they stopped, at this speed; songs keep theirs"), "${vm.sound.talkSpeed}×") {
                    val all = com.rymplayer.data.TalkPlace.SPEEDS
                    val at = all.indexOfFirst { kotlin.math.abs(it - vm.sound.talkSpeed) < 0.01f }
                    vm.changeSound(vm.sound.copy(talkSpeed = all[(at + 1) % all.size]))
                }
            }
            Section(tr("Storage")) {
                val ctx = androidx.compose.ui.platform.LocalContext.current
                // Where downloads go: the system's folder window (an SD card can be picked too).
                var place by androidx.compose.runtime.remember { mutableStateOf(com.rymplayer.data.Downloads.folderName(ctx)) }
                val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { tree ->
                    if (tree != null) {
                        runCatching { com.rymplayer.data.Downloads.useFolder(ctx, tree) }.onFailure { vm.player.message = "${tr("Download location")}: ${it.message}" }
                        place = com.rymplayer.data.Downloads.folderName(ctx)
                    }
                }
                TapRow(Icons.Default.Download, tr("Download location"), tr("Tap to pick a folder (an SD card too)"), place) { pick.launch(null) }
                if (com.rymplayer.data.Downloads.folder(ctx) != null) {
                    TapRow(Icons.Default.Download, tr("Back to Music/RymPlayer"), tr("New downloads go to the phone's Music folder again"), "") {
                        com.rymplayer.data.Downloads.useFolder(ctx, null)
                        place = com.rymplayer.data.Downloads.folderName(ctx)
                    }
                }
                val streams = com.rymplayer.playback.Streams
                var cacheBytes by androidx.compose.runtime.remember { androidx.compose.runtime.mutableLongStateOf(streams.cacheSize(ctx)) }
                val scope = androidx.compose.runtime.rememberCoroutineScope()
                TapRow(Icons.Default.Delete, tr("Clear cache"), "${tr("Played songs kept on this phone")}: ${streams.sizeText(cacheBytes)}", tr("Clear")) {
                    // Up to a gigabyte of files: deleted off the UI thread.
                    val keep = vm.player.current?.videoId
                    scope.launch {
                        val freed = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { streams.clearCache(ctx, keep) }
                        cacheBytes = streams.cacheSize(ctx)
                        vm.player.message = "${tr("Cache cleared")}: ${streams.sizeText(freed)}"
                    }
                }
            }
            Section(tr("Theme")) {
                TapRow(Icons.Default.Palette, tr("Theme"), tr("Classic, RyM YTM (pure black, quick picks and big shelves), RyM Noir (grey tiles, green, a floating player), RyM Material (Material You, your own colors) or RyM Expressive (Material's colors, rounder and bolder) · tap to switch"), vm.themeName) { vm.toggleTheme() }
                // RyM Material has its own colors (below); the color themes are for the other layouts.
                if (vm.materialTheme) MaterialColorSettings(vm)
                else TapRow(Icons.Default.Palette, tr("Colors"), tr("9 looks · tap to change"), vm.palette.ifEmpty { tr("The layout's own") }, onPrev = { vm.cyclePalette(-1) }) { vm.cyclePalette() }
                val glassName = when (vm.liquidGlass) { 1 -> tr("Half app"); 2 -> tr("Full glass"); else -> tr("Off") }
                TapRow(Icons.Default.AutoAwesome, tr("Liquid Glass"), tr("Frosted see-through bars, mini player, menus and player controls over the blurred cover (half), or the lists too (full) · tap to change"), glassName, onPrev = { vm.cycleLiquidGlass(-1) }) { vm.cycleLiquidGlass() }
                if (vm.liquidGlass > 0) TapRow(Icons.Default.Tune, tr("Glass strength"), tr("How tinted and lit the glass is · tap to change"), "${(vm.glassStrength * 100).toInt()}%", onPrev = { vm.cycleGlassStrength(-1) }) { vm.cycleGlassStrength() }
                SwitchRow(Icons.Default.AutoAwesome, tr("Background from the cover"), tr("The player's background changes with each song's cover; off: one calm dark background"), vm.coverBackground) { vm.toggleCoverBackground() }
                SwitchRow(Icons.Default.AutoAwesome, tr("Liquid Aurora"), tr("The cover's colors move behind the player with the bass"), vm.aurora) { vm.toggleAurora() }
                SwitchRow(Icons.Default.GraphicEq, tr("Vinyl record"), tr("The cover turns like a record: faster with Nightcore, slower with Slowed"), vm.vinyl) { vm.toggleVinyl() }
                TapRow(Icons.Default.Download, tr("Import colors"), tr("Copy a theme's JSON (from the PC's export), then tap here"), tr("Import")) { vm.importTheme() }
                TapRow(Icons.Default.SwapHoriz, tr("Export colors"), tr("Copies these colors as JSON"), tr("Export")) { vm.exportTheme() }
                TapRow(Icons.Default.Tune, tr("Animation frame rate"), tr("Animations stop on battery saver or under 20% · tap to change"), if (vm.fpsCap == 0) tr("As fast as the screen") else "${vm.fpsCap} FPS", onPrev = { vm.cycleFps(-1) }) { vm.cycleFps() }
                SwitchRow(Icons.Default.Tune, tr("Performance monitor"), tr("Frames a second, frame time and memory in a corner"), vm.perfBadge) { vm.togglePerfBadge() }
                SwitchRow(Icons.Default.GraphicEq, tr("Prefer lossless (FLAC)"), tr("Looks for the song as FLAC on the Internet Archive first (free and legal); YouTube when it isn't there"), vm.preferLossless) { vm.togglePreferLossless() }
            }
            Section(tr("AI (smarter RaM points)")) { AiSettings(vm) }
            Section(tr("Sound")) {
                val snd = vm.sound
                TapRow(Icons.Default.SwapHoriz, tr("Crossfade"), tr("The end of a song fades out as the next fades in · tap to change"), if (snd.crossfade == 0) tr("Off") else "${snd.crossfade} s", onPrev = { vm.changeSound(snd.copy(crossfade = Math.floorMod(snd.crossfade - 1, 11))) }) {
                    vm.changeSound(snd.copy(crossfade = (snd.crossfade + 1) % 11))
                }
                Divider()
                SwitchRow(Icons.Default.AutoAwesome, tr("Smart Automix"), tr("Songs blend like a DJ mix: on the fade-out, on the beat, without the basses clashing"), snd.automix) { vm.changeSound(snd.copy(automix = !snd.automix)) }
                TapRow(Icons.Default.MicOff, tr("Volume up to"), tr("Louder than the phone's top volume; a limiter keeps it clean · tap to change"), "${(snd.boost * 100).toInt()}%") {
                    val all = listOf(1f, 1.5f, 2f, 3f)
                    val at = all.indexOfFirst { kotlin.math.abs(it - snd.boost) < 0.01f }
                    vm.changeSound(snd.copy(boost = all[(at + 1) % all.size]))
                }
                SwitchRow(Icons.Default.MicOff, tr("Lyrics on the lock screen"), tr("The sung line under the song's name on the lock screen and in the notification"), vm.lockLyrics) { vm.toggleLockLyrics() }
                SwitchRow(
                    Icons.Default.Bedtime, tr("Lyrics when the screen is off (AOD)"),
                    if (vm.aodLyrics && !overlayOk) tr("Off until RyM may \"Display over other apps\" · tap to allow")
                    else tr("Turning the screen off while music plays shows a dim black screen with the clock and the sung line; turn it off again to sleep · needs \"Display over other apps\""),
                    vm.aodLyrics && overlayOk,
                ) { if (vm.aodLyrics && !overlayOk) vm.askOverlay() else vm.toggleAodLyrics() }
                if (vm.aodLyrics) {
                    // Xiaomi blocks the AOD screen until two permissions of its own are on.
                    if (vm.isXiaomi) {
                        TapRow(Icons.Default.Bedtime, tr("Xiaomi, Redmi, POCO: two more permissions"), tr("Other permissions: \"Display pop-up windows while running in the background\" and \"Show on Lock screen\" · tap to open")) { vm.askXiaomiPermissions() }
                    }
                    var fullScreenOk by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(vm.fullScreenAllowed()) }
                    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) {
                        fullScreenOk = vm.fullScreenAllowed()
                        onPauseOrDispose { }
                    }
                    if (!fullScreenOk) {
                        TapRow(Icons.Default.Bedtime, tr("Full-screen notifications"), tr("The second way the AOD screen comes up (like an alarm) · tap to allow")) { vm.askFullScreen() }
                    }
                }
                // AutoEq: the headphones' measured correction as the custom EQ.
                var findPhones by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                TapRow(Icons.Default.Headphones, tr("Headphones (AutoEq)"), tr("Type your headphones' model (like WH-1000XM4): the equalizer is set from AutoEq's measurement"), vm.autoEqName.ifEmpty { tr("None") }) { findPhones = true }
                if (findPhones) {
                    var typed by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf("") }
                    var hits by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(emptyList<com.rymplayer.data.AutoEq.Headphone>()) }
                    var looking by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                    val scope = androidx.compose.runtime.rememberCoroutineScope()
                    androidx.compose.material3.AlertDialog(
                        onDismissRequest = { findPhones = false },
                        title = { Text(tr("Headphones (AutoEq)")) },
                        text = {
                            Column {
                                OutlinedTextField(typed, { typed = it }, singleLine = true, placeholder = { Text("WH-1000XM4") })
                                if (looking) Text(tr("Looking in AutoEq…"), color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 8.dp))
                                for (h in hits) {
                                    TextButton({ vm.useHeadphones(h); findPhones = false }) { Text(if (h.by.isEmpty()) h.name else "${h.name} · ${h.by}") }
                                }
                            }
                        },
                        confirmButton = {
                            TextButton({
                                looking = true
                                scope.launch {
                                    hits = vm.findHeadphones(typed)
                                    looking = false
                                    if (hits.isEmpty()) vm.status = tr("No headphones by that name in AutoEq")
                                }
                            }) { Text(tr("Find")) }
                        },
                        dismissButton = { TextButton({ findPhones = false }) { Text(tr("Cancel")) } },
                    )
                }
                SwitchRow(Icons.Default.MicOff, tr("Remove vocals (karaoke)"), tr("The voice taken out (it sits in the middle of the stereo); the music stays"), snd.vocalsOff) { vm.changeSound(snd.copy(vocalsOff = !snd.vocalsOff)) }
                Divider()
                SwitchRow(Icons.Default.ContentCut, tr("Skip silence"), tr("Silent parts at the start and end of songs are skipped"), snd.skipSilence) { vm.changeSound(snd.copy(skipSilence = !snd.skipSilence)) }
                Divider()
                SwitchRow(Icons.Default.GraphicEq, tr("Even loudness"), tr("Every song at about the same loudness, without sudden loud parts"), snd.normalize) { vm.changeSound(snd.copy(normalize = !snd.normalize)) }
                Divider()
                TapRow(Icons.Default.Equalizer, tr("Equalizer"), tr("Flat, Bass Boost, Vocal, Rock, Pop, or your own (move a band)"), tr(com.rymplayer.playback.Sound.PRESETS[snd.eqPreset].first), onPrev = { vm.changeSound(snd.copy(eqPreset = Math.floorMod(snd.eqPreset - 1, com.rymplayer.playback.Sound.PRESETS.size))) }) {
                    vm.changeSound(snd.copy(eqPreset = (snd.eqPreset + 1) % com.rymplayer.playback.Sound.PRESETS.size))
                }
                Column(Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) {
                    snd.gains.forEachIndexed { i, g ->
                        val hz = com.rymplayer.playback.Sound.BANDS[i]
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(if (hz >= 1000) "${(hz / 1000).toString().removeSuffix(".0")}k" else "${hz.toInt()}", color = Dim, fontSize = 12.sp, modifier = Modifier.width(44.dp))
                            Ltr {
                                androidx.compose.material3.Slider(g, { v ->
                                    // Moving a band makes the preset "Custom".
                                    val custom = snd.gains.toMutableList().also { it[i] = (v * 2).roundToInt() / 2f }
                                    vm.changeSound(snd.copy(eqPreset = com.rymplayer.playback.Sound.PRESETS.lastIndex, eqCustom = custom))
                                }, valueRange = -12f..12f, modifier = Modifier.weight(1f))
                            }
                            Text("${if (g > 0) "+" else ""}${g.toInt()}", color = Dim, fontSize = 12.sp, modifier = Modifier.width(32.dp))
                        }
                    }
                }
            }
            Section(tr("Extensions")) {
                TapRow(Icons.Default.Storefront, tr("Plugin store"), tr("Add features to RyM; without them it stays a music player"), if (vm.plugins.isEmpty()) "" else "${vm.plugins.size}") { vm.storeOpen = true }
                for ((id, version) in vm.plugins) {
                    val name = vm.store?.firstOrNull { it.id == id }?.name ?: id
                    Divider()
                    TapRow(Icons.Default.Extension, name, "${tr("Installed")} $version") { vm.storeOpen = true }
                }
                if (vm.hasVideo) {
                    Divider()
                    TapRow(Icons.Default.Link, tr("Download from a link"), tr("Paste a link from YouTube or any site")) { vm.linkOpen = true }
                }
            }
            Section(tr("Updates and beta")) {
                SwitchRow(Icons.Default.SystemUpdate, tr("Check for updates automatically"), tr("Every 12 hours, and when the app opens"), vm.autoUpdates) { vm.toggleAutoUpdates() }
                Divider()
                SwitchRow(Icons.Default.Science, tr("Beta updates"), tr("Test versions (pre-releases) count as updates too"), vm.betaUpdates) { vm.toggleBetaUpdates() }
                Divider()
                ListItem(
                    headlineContent = { Text(tr("Check for updates"), fontWeight = FontWeight.SemiBold) },
                    supportingContent = { Text("${tr("You have")} ${vm.versionName}", fontSize = 13.sp) },
                    leadingContent = { Icon(Icons.Default.NewReleases, null) },
                    trailingContent = {
                        if (vm.checking) CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp)
                        else OutlinedButton({ vm.checkUpdates(true) }) { Text(tr("Check")) }
                    },
                    colors = itemColors,
                )
            }
            Section("RyM huB") {
                SwitchRow(Icons.Default.Forum, tr("Share what I play in RyM huB"), tr("Each song you play shows in the now-playing room of RyM huB, RyM's Discord server"), vm.hubShare) { vm.toggleHubShare() }
                // Linking: the code from the bot's /link; each song then earns listening XP.
                var linkOpen by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                TapRow(Icons.Default.Forum, tr("Link code"), tr("From /link in RyM huB: each song you play then earns listening XP and levels"), if (vm.hubKey.isEmpty()) tr("None") else "✓ " + tr("Linked")) { linkOpen = true }
                if (linkOpen) {
                    var code by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf("") }
                    androidx.compose.material3.AlertDialog(
                        onDismissRequest = { linkOpen = false },
                        title = { Text(tr("Link code")) },
                        text = { OutlinedTextField(code, { code = it.uppercase().take(6) }, singleLine = true, placeholder = { Text("ABC123") }) },
                        confirmButton = { TextButton({ vm.linkHub(code); linkOpen = false }) { Text(tr("Save")) } },
                        dismissButton = {
                            // Linked: the code box can unlink instead.
                            if (vm.hubKey.isNotEmpty()) TextButton({ vm.unlinkHub(); linkOpen = false }) { Text(tr("Unlink")) }
                            else TextButton({ linkOpen = false }) { Text(tr("Cancel")) }
                        },
                    )
                }
                if (vm.hubShare) {
                    var editName by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
                    TapRow(Icons.Default.Forum, tr("Name shown there"), tr("Empty: no name, just the song"), vm.hubName.ifEmpty { tr("None") }) { editName = true }
                    if (editName) {
                        var typed by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(vm.hubName) }
                        androidx.compose.material3.AlertDialog(
                            onDismissRequest = { editName = false },
                            title = { Text(tr("Name shown there")) },
                            text = { OutlinedTextField(typed, { typed = it.take(32) }, singleLine = true) },
                            confirmButton = { TextButton({ vm.chooseHubName(typed); editName = false }) { Text(tr("Save")) } },
                            dismissButton = { TextButton({ vm.chooseHubName(""); editName = false }) { Text(tr("Clear")) } },
                        )
                    }
                }
            }
            Section(tr("Community")) {
                TapRow(Icons.Default.Forum, tr("Join the Discord"), tr("RyM huB: news, help, and songs to share, in Arabic and English")) { open("https://discord.gg/MruRQzuSrd") }
                Divider()
                TapRow(Icons.Default.Code, tr("RyM on GitHub"), tr("The code, releases and bug reports")) { open("https://github.com/${Updates.REPO}") }
            }
            Section(tr("About")) {
                TapRow(Icons.Default.Info, "RyM ${vm.versionName}", tr("Releases and patch notes on GitHub")) { open("https://github.com/${Updates.REPO}/releases") }
                Divider()
                TapRow(Icons.Default.Extension, tr("Plugins on GitHub"), Plugins.PAGE.removePrefix("https://")) { open(Plugins.PAGE) }
            }
            Section(tr("Account")) {
                if (vm.api.signedIn) {
                    TapRow(Icons.AutoMirrored.Filled.Logout, tr("Sign out"), tr("Use another account or none")) { vm.settingsOpen = false; vm.signOut() }
                } else {
                    TapRow(Icons.AutoMirrored.Filled.Login, tr("Sign in with Google"), tr("Your playlists, likes and history")) { vm.settingsOpen = false; vm.signOut() }
                }
            }
        }
    }
}

/** The plugin store: every plugin with Install, Update or Remove. */
@Composable
fun PluginStorePage(vm: AppViewModel) {
    LaunchedEffect(Unit) { if (vm.store == null) vm.loadStore() }
    Column(Modifier.fillMaxSize().background(Page).statusBarsPadding().navigationBarsPadding()) {
        TopBar(tr("Plugin store")) { vm.storeOpen = false }
        Text(tr("Add features to RyM; without them it stays a music player"), color = Dim, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 20.dp))
        val list = vm.store
        if (list == null) {
            Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            return@Column
        }
        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            items(list, key = { it.id }) { p ->
                val installed = vm.plugins[p.id]
                val newer = installed != null && Updates.newer(p.version, installed)
                Card(shape = RoundedCornerShape(18.dp), colors = CardDefaults.cardColors(containerColor = CardColor)) {
                    Column(Modifier.padding(18.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.size(44.dp).background(MaterialTheme.colorScheme.primary.copy(alpha = 0.18f), RoundedCornerShape(12.dp)), Alignment.Center) {
                                Icon(Icons.Default.Extension, null, tint = MaterialTheme.colorScheme.primary)
                            }
                            Spacer(Modifier.width(14.dp))
                            Column(Modifier.weight(1f)) {
                                Text(p.name, fontWeight = FontWeight.Bold, color = Color.White)
                                Text(if (installed != null) "${tr("Installed")} $installed" else "${tr("Version")} ${p.version}", color = Dim, fontSize = 12.sp)
                            }
                        }
                        Spacer(Modifier.padding(top = 10.dp))
                        Text(p.description, color = Color.White.copy(alpha = 0.85f), fontSize = 14.sp)
                        Spacer(Modifier.padding(top = 12.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            when {
                                installed == null -> Button({ vm.setPlugin(p, true) }) { Text(tr("Install")) }
                                newer -> {
                                    Button({ vm.setPlugin(p, true) }) { Text(tr("Update")) }
                                    OutlinedButton({ vm.setPlugin(p, false) }) { Text(tr("Remove")) }
                                }
                                else -> OutlinedButton({ vm.setPlugin(p, false) }) { Text(tr("Remove")) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/** A newer RyM: its version, patch notes and a download button. */
@Composable
fun UpdateDialog(vm: AppViewModel, r: Updates.Release) {
    val ctx = LocalContext.current
    AlertDialog(
        onDismissRequest = { vm.update = null },
        icon = { Icon(Icons.Default.NewReleases, null) },
        title = { Text("${if (r.beta) tr("New beta") else tr("New update")}: RyM ${r.version}") },
        text = {
            Column {
                Text("${tr("You have")} ${vm.versionName}", color = Dim, fontSize = 13.sp)
                Spacer(Modifier.padding(top = 8.dp))
                Text(tr("What's new"), fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
                Column(Modifier.heightIn(max = 360.dp).verticalScroll(rememberScrollState()).padding(top = 6.dp)) {
                    Text(r.plainNotes, fontSize = 14.sp)
                }
                // Downloading in the app.
                vm.updateProgress?.let { p ->
                    Spacer(Modifier.padding(top = 10.dp))
                    Text("${tr("Downloading the update...")} ${(p * 100).toInt()}%", color = Dim, fontSize = 13.sp)
                    androidx.compose.material3.LinearProgressIndicator(progress = { p }, modifier = Modifier.fillMaxWidth().padding(top = 6.dp))
                }
            }
        },
        confirmButton = {
            Button({
                // The APK downloads here and Android's installer opens; without one, the release page.
                if (r.apk != null) vm.installUpdate(r) else {
                    runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(r.page))) }
                    vm.update = null
                }
            }, enabled = vm.updateProgress == null) { Text(if (r.apk != null) tr("Update now") else tr("Download")) }
        },
        dismissButton = { TextButton({ vm.update = null }, enabled = vm.updateProgress == null) { Text(tr("Later")) } },
    )
}

/** Video plugin: download a link from YouTube or any site, as a video or just the sound. */
@Composable
fun LinkDialog(vm: AppViewModel) {
    var url by remember { mutableStateOf("") }
    var asVideo by remember { mutableStateOf(true) }
    AlertDialog(
        onDismissRequest = { vm.linkOpen = false },
        icon = { Icon(Icons.Default.Link, null) },
        title = { Text(tr("Download from a link")) },
        text = {
            Column {
                OutlinedTextField(url, { url = it }, placeholder = { Text(tr("Paste a link from YouTube or any site")) }, singleLine = true)
                Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(asVideo, { asVideo = true }, label = { Text(tr("Video")) })
                    FilterChip(!asVideo, { asVideo = false }, label = { Text(tr("Audio only")) })
                }
            }
        },
        confirmButton = {
            Button({ if (url.isNotBlank()) { vm.downloadLink(url.trim(), asVideo); vm.linkOpen = false } }) { Text(tr("Download")) }
        },
        dismissButton = { TextButton({ vm.linkOpen = false }) { Text(tr("Cancel")) } },
    )
}

/**
 * RyM Material's colors: where they come from (the wallpaper, the playing song's cover, or a
 * color picked here: ready colors, a hue and a colorfulness slider, or a color code), light or
 * dark, the style, and pure black. Every change shows on the whole app at once.
 */
@Composable
private fun MaterialColorSettings(vm: AppViewModel) {
    val m = com.rymplayer.data.MaterialColors
    val source = when (vm.m3Source) { "wallpaper" -> tr("Wallpaper"); "cover" -> tr("The song's cover"); else -> tr("My color") }
    TapRow(Icons.Default.Palette, tr("Material colors from"), tr("Your wallpaper (Android 12 and newer), the playing song's cover, or a color you pick · tap to change"), source, onPrev = { vm.cycleM3Source(-1) }) { vm.cycleM3Source() }
    if (vm.m3Source == "color") {
        androidx.compose.foundation.layout.Row(
            Modifier.fillMaxWidth().horizontalScroll(androidx.compose.foundation.rememberScrollState()).padding(start = 56.dp, end = 16.dp, top = 2.dp, bottom = 10.dp),
            horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(10.dp),
        ) {
            for (c in m.SWATCHES) {
                val chosen = c == vm.m3Seed
                androidx.compose.foundation.layout.Box(
                    Modifier.size(38.dp).clip(androidx.compose.foundation.shape.CircleShape).background(Color(c))
                        .border(if (chosen) 3.dp else 1.dp, if (chosen) MaterialTheme.colorScheme.onBackground else MaterialTheme.colorScheme.outlineVariant, androidx.compose.foundation.shape.CircleShape)
                        .clickable { vm.chooseM3Seed(c) },
                )
            }
        }
        val start = androidx.compose.runtime.remember(vm.m3Source) { m.hueOf(vm.m3Seed) }
        var hue by androidx.compose.runtime.remember(start) { androidx.compose.runtime.mutableFloatStateOf(start.first) }
        var colorful by androidx.compose.runtime.remember(start) { androidx.compose.runtime.mutableFloatStateOf(start.second) }
        // A color picked another way (a swatch, a code): the sliders move to it.
        androidx.compose.runtime.LaunchedEffect(vm.m3Seed) {
            if (m.fromHue(hue, colorful) != vm.m3Seed) m.hueOf(vm.m3Seed).let { (h, k) -> hue = h; colorful = k }
        }
        val live = Color(m.fromHue(hue, colorful))
        val sliderColors = androidx.compose.material3.SliderDefaults.colors(thumbColor = live, activeTrackColor = live)
        Text(tr("Hue"), fontSize = 13.sp, color = Dim, modifier = Modifier.padding(start = 56.dp))
        androidx.compose.material3.Slider(
            hue, { hue = it; vm.previewM3Seed(m.fromHue(hue, colorful)) }, valueRange = 0f..360f,
            onValueChangeFinished = { vm.chooseM3Seed(m.fromHue(hue, colorful)) }, colors = sliderColors,
            modifier = Modifier.padding(start = 48.dp, end = 16.dp),
        )
        Text(tr("Colorfulness"), fontSize = 13.sp, color = Dim, modifier = Modifier.padding(start = 56.dp))
        androidx.compose.material3.Slider(
            colorful, { colorful = it; vm.previewM3Seed(m.fromHue(hue, colorful)) }, valueRange = 0f..1f,
            onValueChangeFinished = { vm.chooseM3Seed(m.fromHue(hue, colorful)) }, colors = sliderColors,
            modifier = Modifier.padding(start = 48.dp, end = 16.dp),
        )
        var code by androidx.compose.runtime.remember(vm.m3Seed) { androidx.compose.runtime.mutableStateOf(m.hex(vm.m3Seed)) }
        androidx.compose.material3.OutlinedTextField(
            code, { t -> code = t; m.parseHex(t)?.let { vm.chooseM3Seed(it) } },
            label = { Text(tr("Color code (#RRGGBB)")) }, singleLine = true,
            leadingIcon = { androidx.compose.foundation.layout.Box(Modifier.size(22.dp).clip(androidx.compose.foundation.shape.CircleShape).background(Color(vm.m3Seed))) },
            modifier = Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp),
        )
    }
    Divider()
    val mode = when (vm.m3Mode) { "dark" -> tr("Dark"); "light" -> tr("Light"); else -> tr("Like the phone") }
    TapRow(Icons.Default.DarkMode, tr("Light or dark"), tr("Follows the phone, or always dark or light · tap to change"), mode, onPrev = { vm.cycleM3Mode(-1) }) { vm.cycleM3Mode() }
    val style = when (vm.m3Style) {
        com.rymplayer.data.MaterialColors.Style.Tonal -> tr("Tonal")
        com.rymplayer.data.MaterialColors.Style.Vibrant -> tr("Vibrant")
        com.rymplayer.data.MaterialColors.Style.Mono -> tr("Greys")
    }
    val styleAbout = tr("Tonal: calm, like Android's own. Vibrant: more colorful. Greys: no color · tap to change") +
        if (vm.m3Source == "wallpaper") " · " + tr("the wallpaper's colors keep Android's own style") else ""
    TapRow(Icons.Default.Tune, tr("Color style"), styleAbout, style, onPrev = { vm.cycleM3Style(-1) }) { vm.cycleM3Style() }
    if (vm.m3Mode != "light") {
        SwitchRow(Icons.Default.DarkMode, tr("Pure black"), tr("Dark pages pure black, for OLED screens (saves battery)"), vm.m3Black) { vm.toggleM3Black() }
    }
}

/**
 * RyM AI: the provider (Gemini, Groq and OpenRouter have free keys; Ollama runs on a computer),
 * its key (kept sealed), the model, which helps are on, and a test. Only song titles and artists
 * are sent.
 */
@Composable
private fun AiSettings(vm: AppViewModel) {
    val p = vm.aiProvider
    TapRow(Icons.Default.AutoAwesome, tr("AI"), tr("Helps RaM points: tells the kinds apart, orders Up next, picks songs for you · tap to change"), tr(p.title), onPrev = { vm.cycleAiProvider(-1) }) { vm.cycleAiProvider() }
    if (p == com.rymplayer.data.Ai.Provider.Off) return
    Text(tr(p.keyFrom), fontSize = 13.sp, color = Dim, modifier = Modifier.padding(start = 56.dp, end = 16.dp, bottom = 6.dp))
    if (p.needsKey || p == com.rymplayer.data.Ai.Provider.Custom) {
        var key by androidx.compose.runtime.remember(p) { androidx.compose.runtime.mutableStateOf("") }
        androidx.compose.material3.OutlinedTextField(
            key, { key = it },
            label = { Text(if (vm.aiKeySaved) tr("API key (saved; paste a new one to change)") else tr("API key")) },
            singleLine = true,
            visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation(),
            trailingIcon = { TextButton({ vm.setAiKey(key); key = "" }) { Text(tr("Save")) } },
            modifier = Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp),
        )
    }
    // The model: automatic (the newest fitting one from the provider's list), or one picked from that list.
    val ctx0 = androidx.compose.ui.platform.LocalContext.current
    val auto = com.rymplayer.data.Ai.autoModel(ctx0, p) ?: p.model.ifEmpty { "?" }
    TapRow(Icons.Default.Tune, tr("Model"), tr("Automatic: the newest that fits, from the provider's own list · tap to pick another"),
        vm.aiModel.ifEmpty { "${tr("Automatic")} ($auto)" }, onPrev = { vm.cycleAiModel(-1) }) { vm.cycleAiModel() }
    if (p == com.rymplayer.data.Ai.Provider.Custom) {
        var model by androidx.compose.runtime.remember(p) { androidx.compose.runtime.mutableStateOf(vm.aiModel) }
        androidx.compose.material3.OutlinedTextField(
            model, { model = it; vm.chooseAiModel(it) },
            label = { Text(tr("Model")) }, singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp),
        )
    }
    if (p == com.rymplayer.data.Ai.Provider.Custom || p == com.rymplayer.data.Ai.Provider.Ollama) {
        var base by androidx.compose.runtime.remember(p) { androidx.compose.runtime.mutableStateOf(vm.aiBase) }
        androidx.compose.material3.OutlinedTextField(
            base, { base = it; vm.chooseAiBase(it) },
            label = { Text(tr("Address (Custom only)")) }, placeholder = { Text("http://192.168.1.10:11434/v1") }, singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp),
        )
    }
    Divider()
    SwitchRow(Icons.Default.Tune, tr("Tell the kinds apart"), tr("Artists RaM points doesn't know: the AI says songs, Husseini, Quran, nasheeds or talks (your own word still wins)"), vm.aiKinds) { vm.toggleAi("kinds") }
    SwitchRow(Icons.Default.Tune, tr("Order Up next"), tr("The songs RaM points picked, in the order that fits what's playing"), vm.aiUpNext) { vm.toggleAi("up_next") }
    SwitchRow(Icons.Default.AutoAwesome, tr("AI picks on the home page"), tr("A shelf of songs for your taste (asked every 12 hours)"), vm.aiPicks) { vm.toggleAi("picks") }
    val ctx = androidx.compose.ui.platform.LocalContext.current
    val sorted = androidx.compose.runtime.remember(vm.aiStatus) { com.rymplayer.data.RamPoints.aiKindCount(ctx) }
    val about = listOf(vm.aiStatus.ifEmpty { com.rymplayer.data.Ai.status }, if (sorted > 0) "${tr("Artists sorted by the AI")}: $sorted" else "", tr("What's sent: song titles and artists only"))
        .filter { it.isNotEmpty() }.joinToString(" · ")
    TapRow(Icons.Default.AutoAwesome, tr("Test the AI"), about, tr("Test")) { vm.testAi() }
    TapRow(Icons.Default.AutoAwesome, tr("Describe my taste"), vm.tasteText.ifEmpty { tr("What RaM points learned about you, in a few sentences (one question; artists' names only are sent)") }, tr("Describe")) { vm.describeTaste() }
    var fix by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf("") }
    androidx.compose.material3.OutlinedTextField(
        fix, { fix = it },
        label = { Text(tr("Correct it")) }, placeholder = { Text(tr("Like: less Metallica, more Kadim (fewer or more of them in Up next and For you)")) }, singleLine = true,
        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Send),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSend = { if (fix.isNotBlank()) { vm.describeTaste(fix.trim()); fix = "" } }),
        modifier = Modifier.fillMaxWidth().padding(start = 56.dp, end = 16.dp, bottom = 8.dp),
    )
}
