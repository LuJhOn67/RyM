package com.rymplayer

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.rymplayer.data.Downloads
import com.rymplayer.data.FeedMemory
import com.rymplayer.data.PageCache
import com.rymplayer.data.LIKED_ID
import com.rymplayer.data.Link
import com.rymplayer.data.Lrclib
import com.rymplayer.data.Lyrics
import com.rymplayer.data.LyricSources
import com.rymplayer.data.Recent
import com.rymplayer.data.LyricsCache
import com.rymplayer.data.Playlist
import com.rymplayer.data.SignedOutException
import com.rymplayer.data.Track
import com.rymplayer.data.MusicApi
import com.rymplayer.data.parseDuration
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import com.rymplayer.playback.Player
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** The song a menu is open for, and its place in the queue when opened from "Up next". */
data class MenuFor(val track: Track, val queueIndex: Int? = null)

sealed interface Screen {
    data object Home : Screen
    data object Search : Screen
    data object Library : Screen
    data class Songs(val kind: Kind, val id: String, val title: String) : Screen

    enum class Kind { Playlist, Album, Mix, Radio, Artist, History, Results, Downloads, SoundCloud, SoundCloudLink, Spotify, Device, Lyrics, HomeMix, Smart }
}

/** The focus timer's parts: 25 minutes of work, 5 of break. */
private const val FOCUS_WORK_MS = 25 * 60 * 1000L
private const val FOCUS_BREAK_MS = 5 * 60 * 1000L

class AppViewModel(app: Application) : AndroidViewModel(app) {
    private val prefs = app.getSharedPreferences("rym", Context.MODE_PRIVATE)

    var signedIn by mutableStateOf<Boolean?>(null)
        private set
    var api: MusicApi = MusicApi(null)
        private set
    var status by mutableStateOf("")

    /** Bottom tab; detail pages stack on top of it. */
    var tab by mutableStateOf<Screen>(Screen.Home)
        private set
    val stack = mutableStateListOf<Screen.Songs>()
    val screen: Screen get() = stack.lastOrNull() ?: tab

    var home by mutableStateOf<List<Track>>(emptyList())
        private set
    var homeLoading by mutableStateOf(false)
        private set
    var playlists by mutableStateOf<List<Playlist>>(emptyList())
        private set
    val pages = androidx.compose.runtime.mutableStateMapOf<Screen.Songs, List<Track>>()
    var query by mutableStateOf("")

    /** Suggestions under the search box: the account's search history first (the same as on the PC). */
    var suggestions by mutableStateOf<List<com.rymplayer.data.MusicApi.Suggestion>>(emptyList())
        private set
    private var suggestJob: Job? = null

    /** Typing in the search box: suggestions once it pauses for a moment. */
    fun typeQuery(q: String) {
        query = q
        askSuggestions(250)
    }

    fun askSuggestions(waitMs: Long = 0) {
        suggestJob?.cancel()
        val text = query.trim()
        suggestJob = viewModelScope.launch {
            delay(waitMs)
            suggestions = runCatching { api.searchSuggestions(text) }.getOrDefault(emptyList())
        }
    }

    /** A past search taken off the account's history. */
    fun forgetSearch(s: com.rymplayer.data.MusicApi.Suggestion) {
        suggestions = suggestions - s
        val token = s.forget?.takeIf { it.isNotEmpty() } ?: return
        viewModelScope.launch { runCatching { api.forgetSearch(token) } }
    }

    fun searchFor(text: String) {
        query = text
        search()
    }
    val liked = mutableStateListOf<String>()

    val player = Player(app, viewModelScope)
    var lyrics by mutableStateOf<Lyrics?>(null)
        private set
    var lyricsStatus by mutableStateOf("")
        private set
    var playerOpen by mutableStateOf(false)
    /** Song menu (bottom sheet), shown over everything; null when closed. */
    var menu by mutableStateOf<MenuFor?>(null)
    private var lyricsJob: Job? = null

    /** Every source's lyrics for the playing song (the lyrics view's switcher), once asked for. */
    var lyricsSources by mutableStateOf<List<Lyrics>>(emptyList())
        private set
    var lookingForSources by mutableStateOf(false)
        private set
    private var sourcesFor: String? = null
    private var sourcesJob: Job? = null

    init {
        // Likes made on the PC (RyM Link).
        com.rymplayer.playback.Link.onLike = { id, on -> likedElsewhere(id, on) }
    }

    init {
        I18n.arabic = prefs.getBoolean("arabic", false)
        com.rymplayer.data.YtMusicApi.init(app)
        com.rymplayer.data.YtMusicApi.arabic = I18n.arabic
        com.rymplayer.playback.Streams.warmUp()
        com.rymplayer.playback.Streams.connections = prefs.getInt("dl_connections", 8)
        com.rymplayer.playback.Streams.pieceMb = prefs.getInt("dl_piece_mb", 0)
        val cookie = com.rymplayer.data.SecureCookie.read(prefs)
        // A guest last time is a guest again (the welcome screen showed at every start).
        if (cookie != null) start(cookie) else if (prefs.getBoolean("guest", false)) guest() else signedIn = false
        player.onTrackChanged = ::loadLyrics
        followLyrics()
        feedHub()
        player.likedSongs = { likedTracks }
        // What was playing last time, paused where it was left.
        player.restoreSession()
        player.useVlc = prefs.getBoolean("vlc", false)
    }

    // ---------------------------------------------------------------- settings, updates, plugins

    /** Full-screen pages over everything: settings, the plugin store, a video. */
    var settingsOpen by mutableStateOf(false)
    /** "Your recap" (listening stats) is open. */
    var recapOpen by mutableStateOf(false)

    /** Sound settings (applied by the playback service as they're saved). */
    var sound by mutableStateOf(com.rymplayer.playback.Sound.load(app))
        private set

    fun changeSound(s: com.rymplayer.playback.Sound.Settings) {
        sound = s
        com.rymplayer.playback.Sound.save(getApplication(), s)
    }

    /** Sleep timer: minutes from now, null for the end of the song, 0 to turn it off. */
    fun setSleep(minutes: Int?) {
        val at = when (minutes) {
            null -> -1L
            0 -> 0L
            else -> System.currentTimeMillis() + minutes * 60_000L
        }
        changeSound(com.rymplayer.playback.Sound.load(getApplication()).copy(sleepAt = at))
        status = tr(if (at == 0L) "Sleep timer off" else if (at < 0) "The music stops after this song" else "Sleep timer set")
    }

    /** The floating lyrics line over the app. */
    var lyricsPill by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("lyrics_pill", false))
        private set

    fun toggleLyricsPill() {
        lyricsPill = !lyricsPill
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("lyrics_pill", lyricsPill).apply()
    }

    /** RaM points: For you keeps to this kind (null: every kind heard). */
    var onlyKind by mutableStateOf(com.rymplayer.data.RamPoints.onlyKind(app))
        private set

    /** RaM points in the settings: songs with points and the top artists. */
    var ramSummary by mutableStateOf(com.rymplayer.data.RamPoints.Summary(0, emptyList()))
        private set

    fun refreshRamSummary() {
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val s = com.rymplayer.data.RamPoints.summary(getApplication())
            launch(kotlinx.coroutines.Dispatchers.Main) { ramSummary = s }
        }
    }

    /** The day the points reset by themselves ("" = none), and the weekly reset (off unless turned on). */
    var ramResetDate by mutableStateOf(com.rymplayer.data.RamPoints.resetDate(app))
        private set
    var ramWeeklyReset by mutableStateOf(com.rymplayer.data.RamPoints.weeklyReset(app))
        private set

    fun chooseResetDate(date: String) {
        ramResetDate = date
        com.rymplayer.data.RamPoints.setResetDate(getApplication(), date)
    }

    fun chooseWeeklyReset(on: Boolean) {
        ramWeeklyReset = on
        com.rymplayer.data.RamPoints.setWeeklyReset(getApplication(), on)
    }

    /** The reset the user scheduled, when it's due (looked at when RyM comes to the front). */
    fun checkScheduledReset() {
        val why = com.rymplayer.data.RamPoints.scheduledReset(getApplication()) ?: return
        ramResetDate = com.rymplayer.data.RamPoints.resetDate(getApplication())
        refreshRamSummary()
        player.message = tr(if (why == "date") "Points reset: the day you picked came" else "Points reset: a week passed")
    }

    /** The RaM points written to a file the user picked (Android's save window). */
    fun exportPoints(uri: android.net.Uri) {
        val app = getApplication<Application>()
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val ok = runCatching { app.contentResolver.openOutputStream(uri)?.use { it.write(com.rymplayer.data.RamPoints.exportScores(app).toByteArray()) } }.isSuccess
            status = if (ok) tr("Points saved to") + " " + (uri.lastPathSegment ?: "") else tr("Not a RaM points file")
        }
    }

    /** A RaM points file (from the PC or a phone) merged in: for each song the newer play wins. */
    fun importPoints(uri: android.net.Uri) {
        val app = getApplication<Application>()
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val text = runCatching { app.contentResolver.openInputStream(uri)?.use { it.readBytes().decodeToString() } }.getOrNull()
            if (text == null || text.lineSequence().none { it.startsWith("#reset\t") || it.split('\t').size >= 3 }) {
                status = tr("Not a RaM points file")
                return@launch
            }
            val n = com.rymplayer.data.RamPoints.mergeScores(app, text, restore = true)
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { refreshRamSummary() }
            status = "${tr("Songs added or updated")}: $n"
        }
    }

    fun resetAllPoints() {
        com.rymplayer.data.RamPoints.resetAll(getApplication())
        refreshRamSummary()
        player.message = tr("All points are back to 0")
    }

    fun resetNegativePoints() {
        com.rymplayer.data.RamPoints.resetNegative(getApplication())
        refreshRamSummary()
        player.message = tr("Negative points are back to 0")
    }

    /** RaM points: Up next from familiar songs (0) to new ones (4). */
    var discovery by mutableStateOf(prefs.getInt("discovery", 5).also { com.rymplayer.data.RamPoints.discovery = it })
        private set

    fun cycleDiscovery(step: Int = 1) {
        discovery = (discovery + step).coerceIn(0, 5)
        com.rymplayer.data.RamPoints.discovery = discovery
        prefs.edit().putInt("discovery", discovery).apply()
    }

    fun cycleOnlyKind(step: Int = 1) {
        val all = listOf<com.rymplayer.data.RamPoints.Kind?>(null) + com.rymplayer.data.RamPoints.Kind.entries
        onlyKind = all[Math.floorMod(all.indexOf(onlyKind) + step, all.size)]
        com.rymplayer.data.RamPoints.setOnlyKind(getApplication(), onlyKind)
        // For you is made again for it (it kept the old page, every kind, for half an hour): a
        // moment after the last tap, so going through the kinds asks once.
        kindReload?.cancel()
        kindReload = viewModelScope.launch {
            kotlinx.coroutines.delay(1200)
            homeJob?.cancel()
            homeLoading = false
            loadHome()
        }
    }
    private var kindReload: kotlinx.coroutines.Job? = null

    /** The user says this song's artist is of [kind] (RaM points keeps it). */
    /** "Recommend more" on a song (RaM points). */
    fun recommendMore(t: Track) {
        com.rymplayer.data.RamPoints.recommendMore(getApplication(), t)
        status = "${tr("More like this")}: ${t.artist}"
    }

    /** "Don't recommend": never suggested again; out of Up next if it's waiting there. */
    fun dontRecommend(t: Track) {
        com.rymplayer.data.RamPoints.dontRecommend(getApplication(), t)
        val i = player.queue.indexOfFirst { it.videoId == t.videoId }
        if (i > player.index) player.take(i, tr("Won't be suggested"))
        else status = "${tr("Won't be suggested")}: ${t.title}"
    }

    fun setArtistKind(t: Track, kind: com.rymplayer.data.RamPoints.Kind) {
        com.rymplayer.data.RamPoints.correct(getApplication(), t, kind)
        status = "${com.rymplayer.data.Radio.firstArtist(t.artist).ifEmpty { t.artist }}: ${tr(kind.title)}"
    }

    /** yt-dlp from the nightly builds, and what the last update said. */
    var ytdlpNightly by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("ytdlp_nightly", false))
        private set
    var ytdlpStatus by mutableStateOf("")
        private set

    fun toggleYtdlpNightly() {
        ytdlpNightly = !ytdlpNightly
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("ytdlp_nightly", ytdlpNightly).apply()
    }

    /** Settings > Network & Parsers: which engine finds songs (ytmusicapi, the built-in one as the rollback). */
    var musicEngine by mutableStateOf(com.rymplayer.data.YtMusicApi.engine)
        private set
    var parsersStatus by mutableStateOf("")

    fun cycleEngine(step: Int = 1) {
        val all = com.rymplayer.data.YtMusicApi.Engine.entries
        musicEngine = all[Math.floorMod(musicEngine.ordinal + step, all.size)]
        com.rymplayer.data.YtMusicApi.setEngine(getApplication(), musicEngine)
    }

    /** yt-dlp and ytmusicapi to their newest, saved links and pages forgotten. */
    fun updateParsers() {
        parsersStatus = tr("Updating…")
        val nightly = ytdlpNightly
        viewModelScope.launch {
            val text = com.rymplayer.data.YtMusicApi.updateParsers(nightly)
            parsersStatus = "${tr("Up to date")} · $text"
        }
    }

    fun updateYtDlp() {
        ytdlpStatus = tr("Updating…")
        val nightly = ytdlpNightly
        viewModelScope.launch {
            ytdlpStatus = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.YtDlp.update(getApplication(), nightly) }
        }
    }

    /** Music Cross Ears: this phone's music can move to a PC of the same account (RyM Link). */
    var crossEars by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("cross_ears", true).also { com.rymplayer.playback.Link.enabled = it })
        private set

    /** The PC's address typed in Settings (the phone on another network than the PC), or "". */
    var pcAddress by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("pc_address", "").orEmpty().also { com.rymplayer.playback.Link.pcAddress = it })
        private set

    fun choosePcAddress(typed: String) {
        pcAddress = typed.trim()
        com.rymplayer.playback.Link.pcAddress = pcAddress
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putString("pc_address", pcAddress).apply()
    }

    fun toggleCrossEars() {
        crossEars = !crossEars
        com.rymplayer.playback.Link.enabled = crossEars
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("cross_ears", crossEars).apply()
    }

    /** The phone's look: RyM YTM (pure black, quick picks, big shelves) or the classic one. */
    var ytmTheme by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("theme_ytm", false))

    /** RyM Noir: RyM YTM's layout in its own colors (#121212, grey tiles, green), the mini player
     *  floating as a rounded bar. The same look as the PC's RyM Noir. */
    var noirTheme by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("theme_noir", false))
        private set

    /** Settings > Colors: a built-in theme's name, "Custom" (imported), or "" (the app's own). */
    var palette by mutableStateOf(com.rymplayer.data.Themes.currentName(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("palette", "").orEmpty()))
        private set
    private var customTheme by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("custom_theme", null)
        ?.let { runCatching { com.rymplayer.data.Themes.fromJson(it) }.getOrNull() })
    /** The color theme in use: none in RyM Material (its colors come from its own settings). */
    val colors: com.rymplayer.data.Themes.Theme?
        get() = if (materialTheme) null else when (palette) { "" -> null; "Custom" -> customTheme; else -> com.rymplayer.data.Themes.preset(palette) }

    private fun choosePalette(name: String) {
        palette = name
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putString("palette", name).apply()
    }

    fun cyclePalette(step: Int = 1) {
        val names = listOf("") + com.rymplayer.data.Themes.presets.map { it.name } + (if (customTheme != null) listOf("Custom") else emptyList())
        choosePalette(names[Math.floorMod(names.indexOf(palette).coerceAtLeast(0) + step, names.size)])
    }

    /** "Prefer lossless (FLAC)": the Internet Archive's FLAC first, YouTube when it isn't there. */
    var preferLossless by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("prefer_lossless", false).also { player.preferLossless = it })
        private set

    fun togglePreferLossless() {
        preferLossless = !preferLossless
        player.preferLossless = preferLossless
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("prefer_lossless", preferLossless).apply()
    }

    /** Where song links come from: 0 InnerTube + yt-dlp, 1 yt-dlp, 2 InnerTube (as on the PC). */
    var audioSource by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getInt("audio_source", 0).also { com.rymplayer.playback.Streams.useSource(app, it) })
        private set

    fun cycleSource() {
        audioSource = (audioSource + 1) % 3
        com.rymplayer.playback.Streams.useSource(getApplication(), audioSource)
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putInt("audio_source", audioSource).apply()
    }

    /** Animations' frames a second (0: as fast as the screen) and the performance badge. */
    var fpsCap by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getInt("fps_cap", 60).also { com.rymplayer.ui.animFps = it })
        private set
    var perfBadge by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("perf_badge", false))
        private set

    /** Data saver: about 70 kbps on mobile data (backlog 51). */
    var dataSaver by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("data_saver", false))
        private set

    fun toggleDataSaver() {
        dataSaver = !dataSaver
        com.rymplayer.playback.Streams.dataSaver = dataSaver
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("data_saver", dataSaver).apply()
    }

    /** Downloads only on Wi-Fi (backlog 52). */
    var wifiDownloads by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("wifi_downloads", false))
        private set

    fun toggleWifiDownloads() {
        wifiDownloads = !wifiDownloads
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("wifi_downloads", wifiDownloads).apply()
    }

    /** A download would use mobile data while "Wi-Fi only" is on: it says so instead. */
    private fun waitsForWifi(): Boolean {
        if (!wifiDownloads || !com.rymplayer.playback.Streams.onMobileData(getApplication())) return false
        status = tr("Downloads are set to Wi-Fi only")
        return true
    }

    /** The sung line on the lock screen and in the notification (backlog 29). */
    var lockLyrics by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("lock_lyrics", true))
        private set

    fun toggleLockLyrics() {
        lockLyrics = !lockLyrics
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("lock_lyrics", lockLyrics).apply()
        if (!lockLyrics) showOnLockScreen(null)
    }

    /** The line for the lock screen; the service is told only when it changes. */
    private fun showOnLockScreen(line: String?) {
        val shown = line?.takeIf { lockLyrics && it.isNotBlank() }
        if (com.rymplayer.playback.QueueBridge.lyric == shown) return
        com.rymplayer.playback.QueueBridge.lyric = shown
        com.rymplayer.playback.QueueBridge.lyricChanged?.invoke()
    }

    fun cycleFps(step: Int = 1) {
        val steps = listOf(24, 30, 60, 120, 144, 240, 0)
        fpsCap = steps[Math.floorMod(steps.indexOf(fpsCap).coerceAtLeast(0) + step, steps.size)]
        com.rymplayer.ui.animFps = fpsCap
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putInt("fps_cap", fpsCap).apply()
    }

    fun togglePerfBadge() {
        perfBadge = !perfBadge
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("perf_badge", perfBadge).apply()
    }

    /** Battery saver, or under 20% and not charging: animations stop (looked at every 30 s while RyM is in front). */
    fun refreshEco() {
        val ctx = getApplication<Application>()
        val power = ctx.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager
        val battery = ctx.getSystemService(Context.BATTERY_SERVICE) as android.os.BatteryManager
        val level = battery.getIntProperty(android.os.BatteryManager.BATTERY_PROPERTY_CAPACITY)
        com.rymplayer.ui.animPaused = power.isPowerSaveMode || (level in 0..19 && !battery.isCharging)
    }

    private val ecoWatch = viewModelScope.launch {
        while (true) {
            if (player.visible) refreshEco()
            kotlinx.coroutines.delay(30_000)
        }
    }

    /** Liquid Aurora (the cover's colors moving with the bass) and the cover as a spinning record. */
    var aurora by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("aurora", false))
        private set
    var vinyl by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("vinyl", false))
        private set

    /** The player's background follows each song's cover (its colors, and the cover blurred
     *  behind it); off: one calm dark background. */
    var coverBackground by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("cover_bg", true))
        private set

    fun toggleCoverBackground() {
        coverBackground = !coverBackground
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("cover_bg", coverBackground).apply()
    }

    fun toggleAurora() {
        aurora = !aurora
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("aurora", aurora).apply()
    }

    fun toggleVinyl() {
        vinyl = !vinyl
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("vinyl", vinyl).apply()
    }

    /** The colors shown now as JSON, on the clipboard (to paste on the PC or share). */
    fun exportTheme() {
        val t = colors ?: com.rymplayer.data.Themes.Theme(name = "RyM")
        val cm = getApplication<Application>().getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
        cm.setPrimaryClip(android.content.ClipData.newPlainText("RyM theme", t.toJson()))
        player.message = tr("Theme copied: paste it on the PC or share it")
    }

    /** A theme's JSON from the clipboard becomes "Custom". */
    fun importTheme() {
        val cm = getApplication<Application>().getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
        val text = cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(getApplication())?.toString().orEmpty()
        runCatching { com.rymplayer.data.Themes.fromJson(text) }
            .onSuccess { t ->
                customTheme = t
                getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putString("custom_theme", t.toJson()).apply()
                choosePalette("Custom")
                player.message = t.name
            }
            .onFailure { player.message = "${tr("Import colors")}: ${it.message}" }
    }

    /** Classic, then RyM YTM, RyM Noir, RyM Material, then RyM Expressive (Material's colors, its own layout). */
    fun toggleTheme() {
        when {
            expressiveTheme -> { expressiveTheme = false; materialTheme = false; ytmTheme = false; noirTheme = false }
            materialTheme -> expressiveTheme = true
            !ytmTheme -> { ytmTheme = true; noirTheme = false }
            !noirTheme -> noirTheme = true
            else -> { ytmTheme = false; noirTheme = false; materialTheme = true }
        }
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit()
            .putBoolean("theme_ytm", ytmTheme).putBoolean("theme_noir", noirTheme).putBoolean("theme_material", materialTheme)
            .putBoolean("theme_expressive", expressiveTheme).apply()
        com.rymplayer.ui.expressiveUi = expressiveTheme
    }

    val themeName: String get() = if (expressiveTheme) "RyM Expressive" else if (materialTheme) "RyM Material" else if (noirTheme) "RyM Noir" else if (ytmTheme) "RyM YTM" else tr("Classic")

    // ---------------------------------------------------------------- RyM AI

    private val aiPrefs get() = getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE)

    /** The AI's provider (see [com.rymplayer.data.Ai]), its model (empty: the provider's), a custom address. */
    var aiProvider by mutableStateOf(com.rymplayer.data.Ai.Provider.of(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("ai_provider", "Off")))
        private set
    var aiModel by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("ai_model", "").orEmpty())
        private set
    var aiBase by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("ai_base", "").orEmpty())
        private set
    var aiKeySaved by mutableStateOf(com.rymplayer.data.SecureCookie.readNamed(app.getSharedPreferences("rym", Context.MODE_PRIVATE), com.rymplayer.data.Ai.KEY) != null)
        private set
    var aiKinds by mutableStateOf(com.rymplayer.data.Ai.wants(app, "kinds"))
        private set
    var aiUpNext by mutableStateOf(com.rymplayer.data.Ai.wants(app, "up_next"))
        private set
    var aiPicks by mutableStateOf(com.rymplayer.data.Ai.wants(app, "picks"))
        private set
    /** The last test's answer (or how the last question went). */
    var aiStatus by mutableStateOf("")
        private set

    fun cycleAiProvider(step: Int = 1) {
        val all = com.rymplayer.data.Ai.Provider.entries
        aiProvider = all[Math.floorMod(all.indexOf(aiProvider) + step, all.size)]
        // Another provider's model name doesn't fit this one.
        aiModel = ""
        aiModels = emptyList()
        aiStatus = ""
        aiPrefs.edit().putString("ai_provider", aiProvider.name).putString("ai_model", "").apply()
        com.rymplayer.data.Ai.forgetPicks(getApplication())
    }

    fun setAiKey(key: String) {
        com.rymplayer.data.SecureCookie.writeNamed(aiPrefs, com.rymplayer.data.Ai.KEY, key)
        aiKeySaved = key.isNotBlank()
        com.rymplayer.data.Ai.forgetPicks(getApplication())
    }

    fun chooseAiModel(model: String) {
        aiModel = model.trim()
        aiPrefs.edit().putString("ai_model", aiModel).apply()
    }

    /** The provider's models (read from it), for the settings' list; "" first is automatic. */
    var aiModels by mutableStateOf<List<String>>(emptyList())
        private set

    /** Steps through automatic and the provider's models (read the first time). */
    fun cycleAiModel(step: Int = 1) {
        val s = com.rymplayer.data.Ai.settings(getApplication()) ?: run { aiStatus = tr("Pick an AI and paste its key first"); return }
        if (aiModels.isEmpty()) {
            aiStatus = tr("Asking…")
            viewModelScope.launch {
                runCatching { com.rymplayer.data.Ai.models(s) }
                    .onSuccess { aiModels = it; aiStatus = "${tr("Models")}: ${it.size}"; if (it.isNotEmpty()) cycleAiModel(step) }
                    .onFailure { aiStatus = it.message ?: it.javaClass.simpleName }
            }
            return
        }
        val all = listOf("") + aiModels
        chooseAiModel(all[Math.floorMod(all.indexOf(aiModel).coerceAtLeast(0) + step, all.size)])
    }

    fun chooseAiBase(base: String) {
        aiBase = base.trim()
        aiPrefs.edit().putString("ai_base", aiBase).apply()
    }

    /** "kinds", "up_next" or "picks" on or off. */
    fun toggleAi(what: String) {
        val on = !com.rymplayer.data.Ai.wants(getApplication(), what)
        aiPrefs.edit().putBoolean("ai_$what", on).apply()
        when (what) {
            "kinds" -> aiKinds = on
            "up_next" -> aiUpNext = on
            "picks" -> { aiPicks = on; com.rymplayer.data.Ai.forgetPicks(getApplication()) }
        }
    }

    /** "Describe my taste": the AI's words, or what "Correct it" changed. */
    var tasteText by mutableStateOf("")
        private set

    fun describeTaste(fix: String? = null) {
        val s = com.rymplayer.data.Ai.settings(getApplication())
        if (s == null) {
            tasteText = tr("Pick an AI and paste its key first")
            return
        }
        tasteText = tr("Asking…")
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val text = runCatching {
                if (fix == null) com.rymplayer.data.Ai.describeTaste(getApplication(), s) else com.rymplayer.data.Ai.fixTaste(getApplication(), s, fix)
            }.getOrElse { it.message ?: it.javaClass.simpleName }
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { tasteText = text }
        }
    }

    /** "Why this song?" from a song's menu. */
    fun why(t: Track) {
        val likedNow = liked.toSet()
        // Off the screen's thread: it reads the points (and, the first time, the song-ends log).
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val text = com.rymplayer.data.RamPoints.whyText(getApplication(), t, likedNow)
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { status = text }
        }
    }

    fun testAi() {
        val s = com.rymplayer.data.Ai.settings(getApplication())
        if (s == null) {
            aiStatus = tr("Pick an AI and paste its key first")
            return
        }
        aiStatus = tr("Asking…")
        viewModelScope.launch {
            aiStatus = runCatching { com.rymplayer.data.Ai.test(s) }.getOrElse { it.message ?: it.javaClass.simpleName }
        }
    }

    // ---------------------------------------------------------------- Liquid Glass

    /** Liquid Glass: 0 off, 1 half the app (the chrome), 2 full; its strength 0.3 to 1. */
    var liquidGlass by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getInt("liquid_glass", 0).also { com.rymplayer.ui.liquidMode = it })
        private set
    var glassStrength by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getFloat("glass_strength", 0.6f).also { com.rymplayer.ui.liquidK = it })
        private set

    fun cycleLiquidGlass(step: Int = 1) {
        liquidGlass = Math.floorMod(liquidGlass + step, 3)
        com.rymplayer.ui.liquidMode = liquidGlass
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putInt("liquid_glass", liquidGlass).apply()
    }

    fun cycleGlassStrength(step: Int = 1) {
        val steps = listOf(0.3f, 0.4f, 0.5f, 0.6f, 0.7f, 0.8f, 0.9f, 1f)
        val at = steps.indexOfFirst { kotlin.math.abs(it - glassStrength) < 0.05f }.let { if (it < 0) 3 else it }
        glassStrength = steps[Math.floorMod(at + step, steps.size)]
        com.rymplayer.ui.liquidK = glassStrength
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putFloat("glass_strength", glassStrength).apply()
    }

    // ---------------------------------------------------------------- RyM Material

    private val m3Prefs get() = getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE)

    /** RyM Material: Material 3's look (the Classic layout), its colors all made from one color. */
    var materialTheme by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("theme_material", false))
        private set

    /**
     * RyM Expressive: RyM Material's colors with a layout of its own (a floating tab bar, tinted
     * pills and a week of listening on Home, a player in the cover's colors with big rounded
     * buttons, card tiles in the Library). On only with RyM Material on.
     */
    var expressiveTheme by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).let { it.getBoolean("theme_expressive", false) && it.getBoolean("theme_material", false) }.also { com.rymplayer.ui.expressiveUi = it })
        private set

    /** Where its color comes from: "wallpaper" (Android 12 and newer), "cover" (the playing song's) or "color" (picked). */
    var m3Source by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("m3_source", null)
        ?: if (android.os.Build.VERSION.SDK_INT >= 31) "wallpaper" else "color")
        private set
    var m3Seed by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getInt("m3_seed", com.rymplayer.data.MaterialColors.SWATCHES[0]))
        private set
    /** "system", "dark" or "light". */
    var m3Mode by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("m3_mode", "system") ?: "system")
        private set
    var m3Style by mutableStateOf(runCatching { com.rymplayer.data.MaterialColors.Style.valueOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("m3_style", "Tonal")!!) }
        .getOrDefault(com.rymplayer.data.MaterialColors.Style.Tonal))
        private set
    /** Dark pages pure black (OLED screens). */
    var m3Black by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("m3_black", false))
        private set

    fun cycleM3Source(step: Int = 1) {
        val all = (if (android.os.Build.VERSION.SDK_INT >= 31) listOf("wallpaper") else emptyList()) + listOf("cover", "color")
        m3Source = all[Math.floorMod(all.indexOf(m3Source).coerceAtLeast(0) + step, all.size)]
        m3Prefs.edit().putString("m3_source", m3Source).apply()
    }

    /** The color while a slider moves: shown at once, saved when it's let go ([chooseM3Seed]). */
    fun previewM3Seed(argb: Int) {
        m3Seed = argb or (0xFF shl 24)
        m3Source = "color"
    }

    fun chooseM3Seed(argb: Int) {
        m3Seed = argb or (0xFF shl 24)
        m3Source = "color"
        m3Prefs.edit().putInt("m3_seed", m3Seed).putString("m3_source", "color").apply()
    }

    fun cycleM3Mode(step: Int = 1) {
        val all = listOf("system", "dark", "light")
        m3Mode = all[Math.floorMod(all.indexOf(m3Mode).coerceAtLeast(0) + step, all.size)]
        m3Prefs.edit().putString("m3_mode", m3Mode).apply()
    }

    fun cycleM3Style(step: Int = 1) {
        val all = com.rymplayer.data.MaterialColors.Style.entries
        m3Style = all[Math.floorMod(all.indexOf(m3Style) + step, all.size)]
        m3Prefs.edit().putString("m3_style", m3Style.name).apply()
    }

    fun toggleM3Black() {
        m3Black = !m3Black
        m3Prefs.edit().putBoolean("m3_black", m3Black).apply()
    }

    /** What RymTheme needs to draw RyM Material; null when it's another layout. */
    val materialLook: com.rymplayer.ui.MaterialLook?
        get() = if (!materialTheme) null else com.rymplayer.ui.MaterialLook(m3Source, m3Seed, m3Mode, m3Style, m3Black, player.current?.thumb)

    /**
     * Lyrics when the screen is off: turning the screen off while music plays shows RyM's own
     * always-on screen (see [AodActivity]). It needs "Display over other apps" to open from the
     * background: asked for when it's turned on.
     */
    var aodLyrics by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("aod_lyrics", false))
        private set

    fun toggleAodLyrics() {
        aodLyrics = !aodLyrics
        val app = getApplication<Application>()
        app.getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("aod_lyrics", aodLyrics).apply()
        if (aodLyrics && !android.provider.Settings.canDrawOverlays(app)) askOverlay()
    }

    /** A Xiaomi, Redmi or POCO phone (HyperOS, MIUI): two permissions of its own, off at first. */
    val isXiaomi: Boolean = android.os.Build.MANUFACTURER.lowercase().let { it == "xiaomi" || it == "redmi" || it == "poco" }

    /** Xiaomi's own permissions page for RyM (pop-up windows in the background, show on lock screen). */
    fun askXiaomiPermissions() {
        val app = getApplication<Application>()
        val tries = listOf(
            android.content.Intent("miui.intent.action.APP_PERM_EDITOR").setClassName("com.miui.securitycenter", "com.miui.permcenter.permissions.PermissionsEditorActivity"),
            android.content.Intent("miui.intent.action.APP_PERM_EDITOR").setClassName("com.miui.securitycenter", "com.miui.permcenter.permissions.AppPermissionsEditorActivity"),
            android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:${app.packageName}")),
        )
        for (intent in tries) {
            val ok = runCatching {
                app.startActivity(intent.putExtra("extra_pkgname", app.packageName).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
            }.isSuccess
            if (ok) return
        }
    }

    /** Android 14+: whether RyM may show full-screen notifications (the AOD screen's second way). */
    fun fullScreenAllowed(): Boolean = android.os.Build.VERSION.SDK_INT < 34 ||
        getApplication<Application>().getSystemService(android.app.NotificationManager::class.java)?.canUseFullScreenIntent() != false

    fun askFullScreen() {
        if (android.os.Build.VERSION.SDK_INT < 34) return
        val app = getApplication<Application>()
        runCatching {
            app.startActivity(
                android.content.Intent(android.provider.Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, android.net.Uri.parse("package:${app.packageName}"))
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }

    /** Android's "Display over other apps" page for RyM (the AOD lyrics open from the background). */
    fun askOverlay() {
        val app = getApplication<Application>()
        runCatching {
            app.startActivity(
                android.content.Intent(android.provider.Settings.ACTION_MANAGE_OVERLAY_PERMISSION, android.net.Uri.parse("package:${app.packageName}"))
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }

    /** The focus timer (Pomodoro): working, on a break, or off; and when this part ends. */
    enum class Focus { Off, Work, Break }
    var focus by mutableStateOf(Focus.Off)
        private set
    var focusEnds by mutableStateOf(0L)
        private set
    private var focusJob: Job? = null
    private var paletteBeforeFocus: String? = null

    /**
     * Starts or stops the focus timer: 25 minutes of calm Lo-Fi with the rain look, then a
     * 5-minute break with the music softer (30%), over and over until stopped.
     */
    fun toggleFocus() {
        if (focus != Focus.Off) {
            focusJob?.cancel()
            focus = Focus.Off
            setDuck(1f)
            paletteBeforeFocus?.let { choosePalette(it) }
            paletteBeforeFocus = null
            player.message = tr("Focus timer off")
            return
        }
        paletteBeforeFocus = palette
        choosePalette("Lo-Fi Rain")
        focusJob = viewModelScope.launch {
            // Calm music to work to: a Lo-Fi song and its radio.
            runCatching { api.search("lofi hip hop chill beats") }.getOrNull()?.firstOrNull { it.link == null }?.let { playRadio(it) }
            while (true) {
                focus = Focus.Work
                setDuck(1f)
                focusEnds = System.currentTimeMillis() + FOCUS_WORK_MS
                player.message = tr("Focus: 25 minutes")
                delay(FOCUS_WORK_MS)
                focus = Focus.Break
                setDuck(0.3f)
                focusEnds = System.currentTimeMillis() + FOCUS_BREAK_MS
                player.message = tr("Break: 5 minutes")
                delay(FOCUS_BREAK_MS)
            }
        }
    }

    private fun setDuck(level: Float) {
        com.rymplayer.playback.QueueBridge.duck = level
        com.rymplayer.playback.QueueBridge.duckChanged?.invoke()
    }

    /** Road Radio: a radio from one of your top songs (RaM points), for the car; a road-trip mix without any. */
    fun roadRadio() {
        val top = com.rymplayer.playback.Link.topSongs(getApplication(), 10)
        top.randomOrNull()?.let {
            playRadio(it)
            return
        }
        viewModelScope.launch {
            runCatching { api.search("road trip songs") }.getOrNull()?.firstOrNull { it.link == null }?.let { playRadio(it) }
        }
    }

    /** Ask what to play when headphones or Bluetooth connect with nothing playing. */
    var headphonesPrompt by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("headphones_prompt", true))
        private set

    fun toggleHeadphonesPrompt() {
        headphonesPrompt = !headphonesPrompt
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("headphones_prompt", headphonesPrompt).apply()
    }

    /** Mix Tastes: this phone's top songs and the nearby PC's (RaM points), in turn, as the queue. */
    fun mixTastes() {
        val pc = player.pc ?: run {
            player.message = tr("No PC heard yet (same Wi-Fi and account, RyM open on it)")
            return
        }
        player.message = tr("Mixing your tastes…")
        viewModelScope.launch {
            val mixed = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                val theirs = com.rymplayer.playback.Link.top(pc.ip, pc.port)
                theirs?.let { com.rymplayer.playback.Link.blend(com.rymplayer.playback.Link.topSongs(getApplication()), it) }
            }
            when {
                mixed == null -> player.message = "${tr("Mix Tastes")}: ${tr("the PC didn't answer")}"
                mixed.isEmpty() -> player.message = tr("No top songs yet on either device")
                else -> {
                    player.message = "${tr("Mix Tastes")}: ${mixed.size}"
                    player.setQueue(mixed, 0)
                }
            }
        }
    }

    /** The signed-in Google account (name, @handle, picture), once looked up. */
    var account by mutableStateOf<com.rymplayer.data.MusicApi.Account?>(null)

    /** The sung line of the playing song's synced lyrics. */
    var lyricLine by mutableStateOf<Int?>(null)
        private set
    var storeOpen by mutableStateOf(false)
    /** Video plugin: the song whose video is showing. */
    var video by mutableStateOf<Track?>(null)
    /** Video plugin: the "download from a link" box is open. */
    var linkOpen by mutableStateOf(false)

    /** The computer's remote is open. */
    var remoteOpen by mutableStateOf(false)

    val versionName: String = runCatching { app.packageManager.getPackageInfo(app.packageName, 0).versionName }.getOrNull().orEmpty()

    var autoUpdates by mutableStateOf(prefs.getBoolean("auto_updates", true))
        private set
    var betaUpdates by mutableStateOf(prefs.getBoolean("beta_updates", false))
        private set
    /** A newer RyM, shown with its patch notes until closed. */
    var update by mutableStateOf<com.rymplayer.data.Updates.Release?>(null)
    var checking by mutableStateOf(false)
        private set
    var lastUpdateCheck by mutableStateOf(prefs.getLong("last_update_check", 0L))
        private set

    fun toggleAutoUpdates() {
        autoUpdates = !autoUpdates
        prefs.edit().putBoolean("auto_updates", autoUpdates).apply()
        UpdateWorker.schedule(getApplication(), autoUpdates)
    }

    fun toggleBetaUpdates() {
        betaUpdates = !betaUpdates
        prefs.edit().putBoolean("beta_updates", betaUpdates).apply()
    }

    /** Looks on GitHub for a newer RyM; [asked]: from the settings, so "up to date" is said too. */
    /** The update downloading in the app (0 to 1), or null. */
    var updateProgress by mutableStateOf<Float?>(null)
        private set

    /**
     * Downloads the new APK here and opens Android's installer on it (no browser). The first time,
     * Android asks to let RyM install apps: its settings page opens, then Update is pressed again.
     */
    fun installUpdate(r: com.rymplayer.data.Updates.Release) {
        val ctx = getApplication<Application>()
        val url = r.apk ?: return
        if (!ctx.packageManager.canRequestPackageInstalls()) {
            status = tr("Allow RyM to install updates, then press Update now again")
            runCatching {
                ctx.startActivity(
                    android.content.Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, android.net.Uri.parse("package:${ctx.packageName}"))
                        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
            return
        }
        if (updateProgress != null) return
        updateProgress = 0f
        viewModelScope.launch {
            val file = runCatching { com.rymplayer.data.Updates.download(ctx, url) { p -> updateProgress = p } }
                .onFailure { status = "${tr("Couldn't update")}: ${it.message}" }
                .getOrNull()
            updateProgress = null
            if (file == null) return@launch
            // Signed differently from the app on the phone, Android only says it doesn't fit: say why.
            if (!sameSigner(ctx, file)) {
                status = tr("This update is signed differently from the RyM on this phone: uninstall RyM, then install the new APK from the release page")
                return@launch
            }
            update = null
            val uri = androidx.core.content.FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", file)
            runCatching {
                ctx.startActivity(
                    android.content.Intent(android.content.Intent.ACTION_VIEW)
                        .setDataAndType(uri, "application/vnd.android.package-archive")
                        .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }.onFailure { status = "${tr("Couldn't update")}: ${it.message}" }
        }
    }

    /** The APK at [file] is signed by the same key as the installed app (when it can't be read: assume so). */
    private fun sameSigner(ctx: Application, file: java.io.File): Boolean = runCatching {
        val pm = ctx.packageManager
        val flags = android.content.pm.PackageManager.GET_SIGNING_CERTIFICATES
        val new = pm.getPackageArchiveInfo(file.path, flags)?.signingInfo?.apkContentsSigners ?: return true
        val mine = pm.getPackageInfo(ctx.packageName, flags).signingInfo?.apkContentsSigners ?: return true
        new.map { it.toCharsString() }.toSet() == mine.map { it.toCharsString() }.toSet()
    }.getOrDefault(true)

    fun checkUpdates(asked: Boolean) {
        if (checking) return
        checking = true
        viewModelScope.launch {
            runCatching { com.rymplayer.data.Updates.check(betaUpdates, versionName) }
                .onSuccess { r ->
                    lastUpdateCheck = System.currentTimeMillis()
                    prefs.edit().putLong("last_update_check", lastUpdateCheck).apply()
                    if (r != null) update = r else if (asked) status = tr("You have the latest version")
                }
                .onFailure { if (asked) status = "${tr("Couldn't check for updates")}: ${it.message}" }
            checking = false
        }
    }

    /** The plugin store's list, and what's installed (id -> version). */
    var store by mutableStateOf<List<com.rymplayer.data.Plugins.Plugin>?>(null)
        private set
    val plugins = androidx.compose.runtime.mutableStateMapOf<String, String>().apply { putAll(com.rymplayer.data.Plugins.installed(app)) }
    val hasVideo: Boolean get() = com.rymplayer.data.Plugins.VIDEO in plugins
    fun hasPlugin(id: String) = id in plugins
    /** The search box looks on SoundCloud (its plugin installed and picked on the search page). */
    var searchSoundCloud by mutableStateOf(false)

    /** Search by lyrics: the words typed are a line of the song (LRCLIB finds the song, YouTube Music plays it). */
    var searchLyrics by mutableStateOf(false)

    /** The songs whose words hold [words]: LRCLIB's matches, each found on YouTube Music (at once). */
    private suspend fun searchByLyrics(words: String): List<Track> = kotlinx.coroutines.coroutineScope {
        // Genius looks in the words; LRCLIB (names only) when Genius has nothing.
        (com.rymplayer.data.LyricSources.geniusByWords(words).distinctBy { (t, a) -> (t + "|" + a).lowercase() }.take(8).ifEmpty { com.rymplayer.data.Lrclib.byWords(words) }).map { (title, artist) ->
            async { runCatching { api.search("$title $artist") }.getOrNull()?.firstOrNull { it.link == null } }
        }.mapNotNull { it.await() }.distinctBy { it.videoId }
    }

    fun loadStore() = viewModelScope.launch {
        runCatching { com.rymplayer.data.Plugins.store(getApplication()) }.onSuccess { list ->
            store = list
            val news = list.filter { p -> plugins[p.id]?.let { com.rymplayer.data.Updates.newer(p.version, it) } == true }
            if (news.isNotEmpty()) status = "${tr("Plugin updates")}: ${news.joinToString { it.name }}"
        }
    }

    /** Installs (or updates) a plugin, or removes it; its features appear or go at once. */
    fun setPlugin(p: com.rymplayer.data.Plugins.Plugin, on: Boolean) {
        com.rymplayer.data.Plugins.set(getApplication(), p.id, if (on) p.version else null)
        if (on) plugins[p.id] = p.version else plugins.remove(p.id)
        status = tr(if (on) "Plugin installed" else "Plugin removed")
    }

    /** Video plugin: the song's music video, full screen (the song pauses). */
    fun watchVideo(t: Track) {
        player.pause()
        playerOpen = false
        video = t
    }

    /** Video plugin: downloads a link from YouTube or any site, as a video or just the sound. */
    fun downloadLink(url: String, asVideo: Boolean, height: Int = 1080) = viewModelScope.launch {
        if (waitsForWifi()) return@launch
        status = "${tr("Downloading")} $url"
        status = runCatching {
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                val file = com.rymplayer.data.YtDlp.downloadAny(getApplication(), url, asVideo, com.rymplayer.data.SecureCookie.read(prefs), height)
                "${tr("Saved to")} ${Downloads.publish(getApplication(), file, asVideo)}"
            }
        }.getOrElse { "${tr("Download failed")}: ${it.message}" }
    }

    // After the settings above exist (Kotlin runs these in order).
    init {
        // Updates: the 12-hour background check, and a look now when it's been that long.
        UpdateWorker.schedule(app, autoUpdates)
        OfflineWorker.schedule(app, prefs.getBoolean(OfflineWorker.ON, false))
        viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) { UpdateWorker.monthRecap(app) }
        if (autoUpdates && System.currentTimeMillis() - lastUpdateCheck > com.rymplayer.data.Updates.EVERY_MS) checkUpdates(false)
        loadStore()
    }

    // ---------------------------------------------------------------- session

    fun start(cookie: String?) {
        com.rymplayer.data.SecureCookie.write(prefs, cookie)
        api = MusicApi(cookie)
        com.rymplayer.playback.Streams.cookie = cookie
        signedIn = cookie != null
        player.api = api
        // Last saved home and playlists show at once; fresh ones replace them when they arrive.
        if (home.isEmpty()) home = PageCache.loadTracks(getApplication(), "home")
        if (cookie != null && playlists.isEmpty()) playlists = PageCache.loadPlaylists(getApplication())
        loadHome()
        if (api.signedIn) {
            viewModelScope.launch {
                try {
                    // Both at once instead of one after the other.
                    val (lists, likedSongs) = coroutineScope {
                        val lists = async { api.libraryPlaylists() }
                        val likedSongs = async { readLiked() }
                        lists.await() to likedSongs.await()
                    }
                    playlists = lists
                    PageCache.savePlaylists(getApplication(), lists)
                    syncLiked(likedSongs)
                } catch (e: SignedOutException) {
                    status = tr("Your session ended. Sign in again.")
                    signOut()
                } catch (e: Exception) {
                    status = e.message.orEmpty()
                }
            }
        }
    }

    fun guest() {
        prefs.edit().putBoolean("guest", true).apply()
        start(null)
        signedIn = true
    }

    fun signOut() {
        com.rymplayer.data.SecureCookie.write(prefs, null)
        prefs.edit().remove("guest").apply()
        // Forget the sign-in page's Google session too, so the next sign-in can pick another account.
        android.webkit.CookieManager.getInstance().removeAllCookies(null)
        player.stop()
        api = MusicApi(null)
        signedIn = false
        // RyM Link stops answering for that account.
        com.rymplayer.playback.Link.account = null
        playlists = emptyList()
        liked.clear()
        localLikes.clear()
        stack.clear()
        // The saved home and playlists were this account's.
        PageCache.clear(getApplication())
        home = emptyList()
    }

    // ---------------------------------------------------------------- navigation

    fun selectTab(s: Screen) {
        stack.clear()
        tab = s
        playerOpen = false
    }

    fun open(page: Screen.Songs) {
        stack += page
        playerOpen = false
        // Downloads and the phone's songs can change at any time; the rest is loaded once.
        if (pages[page] == null || page.kind == Screen.Kind.Downloads || page.kind == Screen.Kind.Device) load(page)
    }

    /** True when something was closed. */
    fun back(): Boolean = when {
        video != null -> { video = null; true }
        recapOpen -> { recapOpen = false; true }
        storeOpen -> { storeOpen = false; true }
        settingsOpen -> { settingsOpen = false; true }
        playerOpen -> { playerOpen = false; true }
        stack.isNotEmpty() -> { stack.removeAt(stack.lastIndex); true }
        tab != Screen.Home -> { tab = Screen.Home; true }
        else -> false
    }

    /** A YouTube Music (or YouTube) link opened in RyM: the song plays, a list opens. */
    /**
     * "Play in RyM" (a link opened in RyM, rym://, or shared to it): a song plays now, picked by
     * hand (RaM points: a song below zero comes back to zero, see Player.start); a list opens.
     */
    fun openLink(link: String) {
        com.rymplayer.data.YouTubeLinks.unwrapRym(link)?.let { return openShared(it) }
        val target = com.rymplayer.data.YouTubeLinks.parse(link)
        if (target == null) {
            status = tr("Not a YouTube Music link")
            return
        }
        settingsOpen = false
        storeOpen = false
        recapOpen = false
        when (target) {
            is com.rymplayer.data.YouTubeLinks.Target.Song -> playSongId(target.videoId)
            is com.rymplayer.data.YouTubeLinks.Target.Playlist -> { playerOpen = false; open(Screen.Songs(Screen.Kind.Playlist, target.id, tr("Playlist"))) }
            is com.rymplayer.data.YouTubeLinks.Target.Mix -> { playerOpen = false; open(Screen.Songs(Screen.Kind.Mix, target.id, tr("Mix"))) }
            is com.rymplayer.data.YouTubeLinks.Target.Album -> { playerOpen = false; open(Screen.Songs(Screen.Kind.Album, target.id, tr("Album"))) }
            is com.rymplayer.data.YouTubeLinks.Target.Artist -> { playerOpen = false; open(Screen.Songs(Screen.Kind.Artist, target.id, tr("Artist"))) }
        }
    }

    /**
     * Shared to RyM ("Play in RyM"): a YouTube Music link opens (a song plays); a Spotify or
     * SoundCloud song plays once it's found; anything else (a list there, words) is searched.
     */
    fun openShared(text: String) {
        val link = com.rymplayer.data.YouTubeLinks.firstLink(text)
        if (link != null) {
            com.rymplayer.data.YouTubeLinks.unwrapRym(link)?.let { return openShared(it) }
            if (com.rymplayer.data.YouTubeLinks.parse(link) != null) return openLink(link)
            if (playSharedSong(link)) return
        }
        query = (link?.takeIf { com.rymplayer.data.Spotify.isLink(it) || com.rymplayer.data.SoundCloud.isLink(it) } ?: text).trim()
        playerOpen = false
        selectTab(Screen.Search)
        search()
    }

    /** A list that plays as soon as it's loaded (a Spotify or SoundCloud song shared to RyM). */
    private var playWhenLoaded: Screen.Songs? = null

    /** A Spotify or SoundCloud song (with its plugin): found, then played. False for anything else. */
    private fun playSharedSong(link: String): Boolean {
        val plugins = com.rymplayer.data.Plugins
        val spotify = com.rymplayer.data.Spotify.parseLink(link)?.first == "track" && hasPlugin(plugins.SPOTIFY)
        val soundCloud = com.rymplayer.data.SoundCloud.isSong(link) && hasPlugin(plugins.SOUNDCLOUD)
        if (!spotify && !soundCloud) return false
        settingsOpen = false
        storeOpen = false
        recapOpen = false
        if (spotify) status = tr("Finding the Spotify songs on YouTube Music...")
        val page = if (spotify) Screen.Songs(Screen.Kind.Spotify, link, "Spotify") else Screen.Songs(Screen.Kind.SoundCloudLink, link, "SoundCloud")
        val ready = pages[page]
        if (ready != null) {
            open(page)
            playLoaded(ready)
        } else {
            playWhenLoaded = page
            open(page)
        }
        return true
    }

    private fun playLoaded(list: List<Track>) {
        val i = list.indexOfFirst { it.link == null }
        if (i < 0) return
        playFrom(list, i)
        playerOpen = true
    }

    /** A song by its id (from a link): its details and songs like it come from its radio. */
    private fun playSongId(videoId: String) {
        viewModelScope.launch {
            val radio = runCatching { api.radio(videoId) }.getOrNull().orEmpty()
            val song = radio.firstOrNull { it.videoId == videoId } ?: Track(videoId, tr("Song"), "")
            player.start(listOf(song), 0)
            playerOpen = true
            player.append(player.tidy(radio.filter { it.videoId != videoId }, song))
        }
    }

    fun openLink(t: Track) {
        FeedMemory.opened(getApplication(), t)
        when (val l = t.link) {
            is Link.Playlist -> open(Screen.Songs(Screen.Kind.Playlist, l.id, t.title))
            is Link.Album -> open(Screen.Songs(Screen.Kind.Album, l.id, t.title))
            is Link.Mix -> open(Screen.Songs(Screen.Kind.Mix, l.id, t.title))
            null -> playRadio(t)
        }
    }

    fun search() {
        val q = query.trim()
        if (q.isEmpty()) return
        val sp = com.rymplayer.data.Spotify.isLink(q)
        val scLink = com.rymplayer.data.SoundCloud.isLink(q)
        val plugins = com.rymplayer.data.Plugins
        when {
            sp && !hasPlugin(plugins.SPOTIFY) -> status = tr("Install the Spotify plugin to open Spotify links")
            scLink && !hasPlugin(plugins.SOUNDCLOUD) -> status = tr("Install the SoundCloud plugin to open SoundCloud links")
            sp -> {
                status = tr("Finding the Spotify songs on YouTube Music...")
                open(Screen.Songs(Screen.Kind.Spotify, q, "Spotify"))
            }
            scLink -> open(Screen.Songs(Screen.Kind.SoundCloudLink, q, "SoundCloud"))
            searchSoundCloud && hasPlugin(plugins.SOUNDCLOUD) -> open(Screen.Songs(Screen.Kind.SoundCloud, q, "SoundCloud: \"$q\""))
            searchLyrics -> open(Screen.Songs(Screen.Kind.Lyrics, q, "${tr("By lyrics")}: \"$q\""))
            else -> viewModelScope.launch {
                // An artist's name: their page (their songs, the most played first), not songs like theirs.
                val artist = runCatching { api.artistNamed(q) }.getOrNull()
                if (artist != null) open(Screen.Songs(Screen.Kind.Artist, artist.second, artist.first))
                else open(Screen.Songs(Screen.Kind.Results, q, "${tr("Results for")} \"$q\""))
            }
        }
    }

    /** RyM AI's shelf on the home page. */
    private val AI_PICKS = "AI picks for you"

    /** When the feed was last fetched; coming back after half an hour fetches a fresh one. */
    var homeLoadedAt = 0L
        private set

    fun refreshHomeIfOld() {
        if (!homeLoading && System.currentTimeMillis() - homeLoadedAt > 30 * 60 * 1000L) loadHome()
    }

    /**
     * A fresh home feed (the same as the PC apps' src/feed.rs): "Recently played" on top, then
     * "For you", a mix of three pools fetched at once (the radios of the last songs played, songs
     * never played or liked, and liked or most played ones, about a third), then YouTube's own
     * shelves (rested items left out, see [FeedMemory]). Scrolled to the bottom it goes on
     * ([loadMoreHome]). The liked songs are read on the way, so hearts are up to date too.
     */
    fun loadHome() {
        if (homeLoading && homeJob?.isActive == true) return
        homeLoading = true
        homeJob = viewModelScope.launch {
            val ctx = getApplication<Application>()
            // A failed refresh keeps what's on screen (the saved feed) instead of emptying it.
            runCatching {
                coroutineScope {
                    val user = api.signedIn
                    val recent = Recent.tracks(ctx)
                    val page = async { api.homePaged(3) }
                    // RyM AI's shelf: kept 6 hours, so mostly instant; a slow answer doesn't hold the page up.
                    val aiPicks = async { kotlinx.coroutines.withTimeoutOrNull(12_000) { runCatching { com.rymplayer.data.Ai.picks(ctx, api) }.getOrNull() }.orEmpty() }
                    val likedSongs = async { if (user) runCatching { readLiked() }.getOrNull() else null }
                    val played = async { if (user) runCatching { api.history() }.getOrDefault(emptyList()) else emptyList() }
                    val home = page.await()
                    val arranged = FeedMemory.arrange(ctx, home.tracks)
                    val likedList = likedSongs.await()
                    likedList?.let(::syncLiked)
                    val history = played.await()
                    // RaM points. Fresh: the radios of the last songs played; new: radios of two liked or
                    // played songs at random (of a kind heard lately, when known).
                    val notes = com.rymplayer.data.RamPoints.load(ctx)
                    val freshSeedTracks = (recent + history).filter { com.rymplayer.data.isYouTube(it.videoId) }.distinctBy { it.videoId }.take(4)
                    val freshSeeds = freshSeedTracks.map { it.videoId }
                    val heardKinds = freshSeedTracks.mapNotNull { notes.kindOf(it) }.toSet()
                    val pool = (likedList.orEmpty().take(80) + history.take(40)).filter { it.videoId !in freshSeeds }
                        .filter { heardKinds.isEmpty() || (notes.kindOf(it)?.let { k -> k in heardKinds } ?: true) }
                    val newSeeds = FeedMemory.pickSeeds(ctx, pool, 2)
                    val newSeedTracks = newSeeds.mapNotNull { id -> pool.firstOrNull { it.videoId == id } }
                    val freshRadios = freshSeedTracks.map { s -> async { s to runCatching { api.radio(s.videoId) }.getOrDefault(emptyList()) } }
                    val newRadios = newSeedTracks.map { s -> async { s to runCatching { api.radio(s.videoId) }.getOrDefault(emptyList()) } }
                    val known = (likedList.orEmpty() + history + recent).map { it.videoId }.toSet()
                    val heard = mutableListOf<Pair<com.rymplayer.data.RamPoints.Kind, Float>>()
                    val cands = mutableListOf<com.rymplayer.data.RamPoints.Candidate>()
                    freshRadios.awaitAll().forEachIndexed { i, (seed, radio) ->
                        val kind = notes.seedKind(seed, radio)
                        notes.learn(kind, seed, radio)
                        heard += kind to 2f / (1 + i)
                        cands += com.rymplayer.data.RamPoints.fromRadio(radio, kind, 10)
                    }
                    (recent + history).filter { it.videoId !in freshSeeds }.take(12).forEachIndexed { i, t ->
                        notes.kindOf(t)?.let { heard += it to 0.6f / (1 + i * 0.3f) }
                    }
                    // "Only this kind" in the settings (a Muharram, say): the page keeps to it.
                    // The season (Muharram, Ramadan) and what's played at this hour count too.
                    val hour = java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY)
                    val kinds = com.rymplayer.data.RamPoints.onlyKind(ctx)?.let { listOf(it) }
                        ?: com.rymplayer.data.RamPoints.pageKinds(heard, com.rymplayer.data.RamPoints.contextWeights(notes, System.currentTimeMillis(), hour))
                    for ((seed, radio) in newRadios.awaitAll()) {
                        val kind = notes.seedKind(seed, radio)
                        notes.learn(kind, seed, radio)
                        cands += com.rymplayer.data.RamPoints.fromRadio(radio, kind, 6)
                    }
                    // YouTube's own home-page songs and shelves: only the page's kinds.
                    val only = com.rymplayer.data.RamPoints.onlyKind(ctx)
                    val fitting = com.rymplayer.data.RamPoints.keepKinds(notes, arranged, kinds, only != null)
                    fitting.filter { it.link == null }.forEach { cands += com.rymplayer.data.RamPoints.Candidate(it, 14, null, false) }
                    (Recent.favourites(ctx, 40) + likedList.orEmpty().take(150)).shuffled().take(60).forEach { cands += com.rymplayer.data.RamPoints.Candidate(it, 4, null, true) }
                    // "Only this kind": the songs played of other kinds aren't shown either.
                    val recentRow = recent.filter { t -> only == null || (notes.kindOf(t) ?: com.rymplayer.data.RamPoints.Kind.Songs) == only }
                        .take(20).map { it.copy(album = FeedMemory.RECENTLY_PLAYED) }
                    val skip = (recentRow.map { it.videoId } + freshSeeds).toMutableSet()
                    val topArtists = Recent.favourites(ctx, 40).map { com.rymplayer.data.Radio.firstArtist(it.artist) }.filter { it.isNotEmpty() }.toSet()
                    val shown = FeedMemory.shownLookup(ctx)
                    // The main kind gets the shelf; a second kind, its own shelf (about two in five).
                    val sizes = if (kinds.size > 1) listOf(24, 16) else listOf(40)
                    val forYou = mutableListOf<Track>()
                    kinds.zip(sizes).forEachIndexed { i, (kind, n) ->
                        val section = if (i == 0) FeedMemory.FOR_YOU else kind.shelf
                        val picked = com.rymplayer.data.RamPoints.forYou(notes, cands, kind, n, skip, known, topArtists, shown, { Recent.playedAt(ctx, it) })
                        skip += picked.map { it.videoId }
                        forYou += picked.map { it.copy(album = section) }
                    }
                    com.rymplayer.data.RamPoints.save(ctx, notes)
                    FeedMemory.seen(ctx, forYou)
                    val inMix = forYou.map { it.videoId }.toSet()
                    val onPage = inMix + recentRow.map { it.videoId }
                    val picks = com.rymplayer.data.RamPoints.keepKinds(notes, aiPicks.await(), kinds, only != null)
                        .filter { it.videoId !in onPage }.map { it.copy(album = AI_PICKS) }
                    val out = recentRow + forYou + picks + fitting.filter { it.link != null || it.videoId !in inMix }
                    // RyM AI: the page's artists RaM points doesn't know get their kind (in the background).
                    viewModelScope.launch { runCatching { com.rymplayer.data.Ai.learnKinds(ctx, out) } }
                    homeCursor = HomeCursor((home.more as? com.rymplayer.data.MusicApi.More.Home)?.token, (freshSeeds + newSeeds).toMutableList(),
                        out.map(FeedMemory::key).toMutableSet(), likedList.orEmpty(), history, kinds.first())
                    out
                }
            }
                .onFailure { if (home.isEmpty()) status = it.message.orEmpty() }
                .onSuccess { fresh ->
                    home = fresh
                    PageCache.saveTracks(ctx, "home", home)
                    homeLoadedAt = System.currentTimeMillis()
                }
            // Songs at the top start right away when tapped.
            com.rymplayer.playback.Streams.prefetchLinks(home.filter { it.link == null }.take(8).map { it.videoId })
            homeLoading = false
        }
    }

    /** Where the home feed goes on from: YouTube's next page, seeds used, what's on the page, the pools. */
    private class HomeCursor(
        var token: com.rymplayer.data.MusicApi.Token?,
        val used: MutableList<String>,
        val shown: MutableSet<String>,
        val liked: List<Track>,
        val history: List<Track>,
        /** The page's main kind of song (the later parts keep to it). */
        val kind: com.rymplayer.data.RamPoints.Kind,
    )
    private var homeCursor: HomeCursor? = null

    /** The next part of a page is on its way (the spinner at the bottom). */
    var loadingMore by mutableStateOf(false)
        private set

    /**
     * The home feed's next part: a mix from three new seeds (one of the songs played lately, two
     * at random) and YouTube's home page further down; nothing already on the page.
     */
    fun loadMoreHome() {
        val c = homeCursor ?: return
        if (loadingMore || homeLoading) return
        loadingMore = true
        viewModelScope.launch {
            val ctx = getApplication<Application>()
            runCatching {
                coroutineScope {
                    val recent = Recent.tracks(ctx)
                    val notes = com.rymplayer.data.RamPoints.load(ctx)
                    // More of the page's main kind (seeds not known yet: their radio tells).
                    val unused = (recent + c.history + c.liked).filter { com.rymplayer.data.isYouTube(it.videoId) && it.videoId !in c.used }
                        .filter { (notes.kindOf(it) ?: c.kind) == c.kind }
                    val seedTracks = (listOfNotNull(recent.firstOrNull { it in unused }) + unused.take(40).shuffled().take(2)).distinctBy { it.videoId }
                    val seeds = seedTracks.map { it.videoId }
                    val radios = seedTracks.map { s -> async { s to runCatching { api.radio(s.videoId) }.getOrDefault(emptyList()) } }
                    val token = c.token
                    val page = async { token?.let { runCatching { api.more(com.rymplayer.data.MusicApi.More.Home(it)) }.getOrNull() } }
                    val known = (c.liked + c.history + recent).map { it.videoId }.toSet()
                    val cands = mutableListOf<com.rymplayer.data.RamPoints.Candidate>()
                    for ((seed, radio) in radios.awaitAll()) {
                        val kind = notes.seedKind(seed, radio)
                        notes.learn(kind, seed, radio)
                        cands += com.rymplayer.data.RamPoints.fromRadio(radio, kind, 10)
                    }
                    val next = page.await()
                    val pageItems = com.rymplayer.data.RamPoints.keepKinds(notes, next?.tracks.orEmpty(), listOf(c.kind), com.rymplayer.data.RamPoints.onlyKind(ctx) != null)
                    pageItems.filter { it.link == null }.forEach { cands += com.rymplayer.data.RamPoints.Candidate(it, 14, null, false) }
                    (Recent.favourites(ctx, 40) + c.liked.take(150)).shuffled().take(60).forEach { cands += com.rymplayer.data.RamPoints.Candidate(it, 4, null, true) }
                    val topArtists = Recent.favourites(ctx, 40).map { com.rymplayer.data.Radio.firstArtist(it.artist) }.filter { it.isNotEmpty() }.toSet()
                    val mixed = com.rymplayer.data.RamPoints.forYou(notes, cands, c.kind, 30, c.shown, known, topArtists, FeedMemory.shownLookup(ctx), { Recent.playedAt(ctx, it) })
                        .map { it.copy(album = FeedMemory.MORE_FOR_YOU) }
                    com.rymplayer.data.RamPoints.save(ctx, notes)
                    FeedMemory.seen(ctx, mixed)
                    c.token = (next?.more as? com.rymplayer.data.MusicApi.More.Home)?.token
                    val mixedKeys = mixed.map(FeedMemory::key).toSet()
                    val shelves = pageItems.filter { FeedMemory.key(it) !in c.shown && FeedMemory.key(it) !in mixedKeys }
                    c.used += seeds
                    (mixed + shelves).also { added -> c.shown += added.map(FeedMemory::key) }
                }
            }.onSuccess { added ->
                home = home + added
                if (added.isEmpty() && c.token == null) homeCursor = null
                com.rymplayer.playback.Streams.prefetchLinks(added.filter { it.link == null }.take(4).map { it.videoId })
            }.onFailure { android.util.Log.w("RyM", "more for you", it) }
            loadingMore = false
        }
    }

    /** Where each open list goes on (search results, playlists). */
    private val pageMore = HashMap<Screen.Songs, com.rymplayer.data.MusicApi.More>()

    /** The next part of a list near its bottom (nothing already in it). */
    fun loadMore(page: Screen.Songs) {
        val more = pageMore[page] ?: return
        if (loadingMore) return
        loadingMore = true
        viewModelScope.launch {
            runCatching { api.more(more) }.onSuccess { part ->
                val have = pages[page].orEmpty().map { it.videoId }.toMutableSet()
                val fresh = part.tracks.filter { have.add(it.videoId) }
                pages[page] = pages[page].orEmpty() + fresh
                if (part.more != null) pageMore[page] = part.more else pageMore.remove(page)
                com.rymplayer.playback.Streams.prefetchLinks(fresh.take(4).map { it.videoId })
            }.onFailure { android.util.Log.w("RyM", "more for ${page.kind}", it) }
            loadingMore = false
        }
    }

    private var homeJob: Job? = null

    // ---------------------------------------------------------------- liked songs, kept in step

    /** Likes made here lately, with when: they win over a synced list YouTube may not have updated yet. */
    private val localLikes = HashMap<String, Pair<Boolean, Long>>()
    private var syncJob: Job? = null

    /** The account's liked songs as YouTube Music has them now (likes from the PC show up here). */
    /** The liked songs as last read (mixed into Up next). */
    private var likedTracks: List<Track> = emptyList()

    /** When the whole liked list was last read (0: not yet). */
    private var likesFullAt = 0L

    /** The liked songs: the whole list at the start and once a day, else the first page merged in (see [com.rymplayer.data.LikedList]). */
    private suspend fun readLiked(): List<Track> {
        // After the view model is fully made (this may start from init).
        kotlinx.coroutines.yield()
        val now = System.currentTimeMillis()
        if (likedTracks.isNotEmpty() && now - likesFullAt < com.rymplayer.data.LikedList.FULL_EVERY_MS) {
            return com.rymplayer.data.LikedList.mergeTop(api.playlist(LIKED_ID), likedTracks) { it.videoId }
        }
        return api.playlistAll(LIKED_ID, Int.MAX_VALUE).also { likesFullAt = now }
    }

    private fun syncLiked(songs: List<Track>) {
        val now = System.currentTimeMillis()
        val ids = LinkedHashSet(songs.map { it.videoId })
        // A like made here stays until YouTube's list shows it (it can take minutes), a day at most.
        localLikes.entries.removeAll { (id, change) -> (id in ids) == change.first || now - change.second > 24 * 60 * 60 * 1000L }
        var shown = songs
        for ((id, change) in localLikes) {
            if (change.first) ids += id else { ids -= id; shown = shown.filter { it.videoId != id } }
        }
        if (liked.toSet() != ids) {
            liked.clear()
            liked += ids
        }
        // Songs liked here that YouTube's list doesn't show yet stay (first, as the newest).
        val listed = shown.map { it.videoId }.toHashSet()
        val before = (likedPages().firstNotNullOfOrNull { pages[it] }.orEmpty() + likedTracks).distinctBy { it.videoId }
        shown = before.filter { it.videoId in ids && it.videoId !in listed } + shown
        likedTracks = shown
        likedPages().forEach { pages[it] = shown }
    }

    private fun likedPages() = pages.keys.filter { it.kind == Screen.Kind.Playlist && it.id == LIKED_ID }

    fun syncLikesNow() {
        if (!api.signedIn || syncJob?.isActive == true) return
        syncJob = viewModelScope.launch { runCatching { readLiked() }.onSuccess(::syncLiked) }
    }

    /**
     * The sung line, moved exactly when the next line is due (one wake-up per line, not a timer
     * ticking all the time), and only while the app is on screen and playing; a seek, a pause or
     * new lyrics start it over. It starts once the view model is fully made (on the next turn of
     * the main thread): started at once from init, it set [lyricLine] before that existed.
     */
    /** RyM huB (Discord): what plays shows in its now-playing room; off unless turned on. */
    var hubShare by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("hub_share", false))
        private set

    /** The name shown with it ("" for none). */
    var hubName by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("hub_name", "").orEmpty())
        private set

    /** The RyM huB member this phone is linked to (their key from /link; "" when none). */
    var hubKey by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("hub_key", "").orEmpty())
        private set

    fun unlinkHub() {
        val key = hubKey
        hubKey = ""
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().remove("hub_key").apply()
        if (key.isNotEmpty()) viewModelScope.launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.HubShare.unlink(key) }
        status = tr("Unlinked from RyM huB")
    }

    fun linkHub(code: String) {
        if (code.isBlank()) return
        viewModelScope.launch {
            val key = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.HubShare.link(code) }
            if (key == null) {
                status = tr("That code didn't work (codes last 15 minutes)")
                return@launch
            }
            hubKey = key
            getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putString("hub_key", key).apply()
            status = tr("Linked to RyM huB")
        }
    }

    fun toggleHubShare() {
        hubShare = !hubShare
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("hub_share", hubShare).apply()
    }

    fun chooseHubName(name: String) {
        hubName = name.trim().take(32)
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putString("hub_name", hubName).apply()
    }

    /** Each song that starts playing goes to RyM huB's now-playing room (once each, when on). */
    private fun feedHub() = viewModelScope.launch(kotlinx.coroutines.Dispatchers.Main) {
        var shared = ""
        androidx.compose.runtime.snapshotFlow { player.current?.takeIf { player.playing } }.collect { t ->
            // Shared, or linked (listening XP): either sends the song.
            if (t == null || (!hubShare && hubKey.isEmpty()) || t.videoId == shared || !com.rymplayer.data.isYouTube(t.videoId)) return@collect
            shared = t.videoId
            val (name, key, share) = Triple(hubName, hubKey, hubShare)
            launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.HubShare.share(t.videoId, name, key, share) }
        }
    }

    private fun followLyrics() = viewModelScope.launch(kotlinx.coroutines.Dispatchers.Main) {
        androidx.compose.runtime.snapshotFlow { listOf(lyrics, player.playing, player.visible, player.seeks, player.current?.videoId, lockLyrics, aodLyrics) }
            .collectLatest {
                // The always-on screen's song.
                player.current.let { t ->
                    com.rymplayer.Aod.title = t?.title.orEmpty()
                    com.rymplayer.Aod.artist = t?.artist.orEmpty()
                    com.rymplayer.Aod.thumb = t?.thumb
                }
                com.rymplayer.Aod.playing = player.playing
                val synced = lyrics?.synced.orEmpty()
                if (synced.isEmpty()) {
                    lyricLine = null
                    showOnLockScreen(null)
                    com.rymplayer.Aod.line = null
                    com.rymplayer.Aod.next = null
                    return@collectLatest
                }
                while (true) {
                    val pos = player.exactPosition()
                    val i = Lrclib.currentLine(synced, pos)
                    lyricLine = i
                    showOnLockScreen(i?.let { synced[it].second })
                    com.rymplayer.Aod.line = i?.let { synced[it].second }
                    com.rymplayer.Aod.next = synced.getOrNull((i ?: -1) + 1)?.second
                    // Off screen it goes on only for the lock screen's line and the always-on screen.
                    if (!player.playing || (!player.visible && !lockLyrics && !aodLyrics)) break
                    val next = synced.getOrNull((i ?: -1) + 1)?.first ?: break
                    delay(((next - pos) / player.speed.coerceAtLeast(0.1f) * 1000).toLong().coerceIn(30L, 10_000L) + 15)
                }
            }
    }

    private var foregroundJob: Job? = null

    /** App on screen: liked songs are re-read every two minutes (and right away). */
    fun onForeground() {
        player.visible = true
        refreshEco()
        checkScheduledReset()
        // Seamless Music: opening RyM here takes the PC's music (if it's playing there).
        player.takeFromPc()
        // The account (name, @handle, picture) for Settings and the home page, and RyM Link's key
        // from it, so a PC signed in to it can take the music over.
        if ((account == null || com.rymplayer.playback.Link.account == null) && api.signedIn) {
            viewModelScope.launch {
                runCatching { api.accountInfo() }
                    .onFailure { android.util.Log.w("RyM", "link: no account (${it.message})") }
                    .getOrNull()?.let { a ->
                        account = a
                        runCatching { com.rymplayer.playback.Link.secretKey(getApplication(), api, a.handle) }
                            // Signed out meanwhile: the key is dropped.
                            .onSuccess { if (api.signedIn) com.rymplayer.playback.Link.account = it }
                            .onFailure { android.util.Log.w("RyM", "link: no key (${it.message})") }
                    }
            }
        }
        if (foregroundJob?.isActive == true) return
        foregroundJob = viewModelScope.launch {
            while (isActive) {
                syncLikesNow()
                delay(120_000)
            }
        }
    }

    fun onBackground() {
        foregroundJob?.cancel()
        // Nothing on screen to update: the position and lyrics stop following until it's back.
        player.visible = false
        player.saveSession()
        Recent.flushListening(getApplication())
    }

    private fun load(page: Screen.Songs) {
        viewModelScope.launch {
            val r = runCatching {
                when (page.kind) {
                    Screen.Kind.Playlist -> api.playlistPaged(page.id).also { p -> p.more?.let { pageMore[page] = it } }.tracks
                    Screen.Kind.Album -> api.album(page.id)
                    Screen.Kind.Mix -> api.mix(page.id)
                    Screen.Kind.Radio -> api.radio(page.id)
                    Screen.Kind.Artist -> api.artist(page.id)
                    Screen.Kind.History -> api.history()
                    Screen.Kind.HomeMix -> homeMix()
                    Screen.Kind.Smart -> com.rymplayer.data.RamPoints.smartList(getApplication(), page.id, Recent.tracks(getApplication()))
                    Screen.Kind.Results -> api.searchPaged(page.id).also { p -> p.more?.let { pageMore[page] = it } }.tracks
                    Screen.Kind.Downloads -> Downloads.list(getApplication())
                    Screen.Kind.Device -> kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.LocalSongs.list(getApplication()) }
                    Screen.Kind.SoundCloud -> com.rymplayer.data.SoundCloud.search(getApplication(), page.id)
                    Screen.Kind.SoundCloudLink -> com.rymplayer.data.SoundCloud.openLink(getApplication(), page.id)
                    Screen.Kind.Spotify -> com.rymplayer.data.Spotify.import(api, page.id)
                    Screen.Kind.Lyrics -> searchByLyrics(page.id)
                }
            }
            r.onFailure {
                android.util.Log.w("RyM", "loading ${page.kind} failed", it)
                status = it.message ?: it.javaClass.simpleName
            }
            pages[page] = r.getOrDefault(emptyList())
            if (playWhenLoaded == page) {
                playWhenLoaded = null
                playLoaded(pages[page].orEmpty())
            }
            com.rymplayer.playback.Streams.prefetchLinks(pages[page].orEmpty().filter { it.link == null }.take(8).map { it.videoId })
        }
    }

    // ---------------------------------------------------------------- playback

    /** "Ok Google, play X on RyM": the first song found for the words plays, with its list after
     *  it; no words: the music goes on. */
    /** Every song on the home page, each once (the shelf's name, kept in `album`, taken off). */
    private fun homeMix(): List<Track> =
        home.filter { it.link == null && it.videoId.isNotEmpty() }.distinctBy { it.videoId }.map { it.copy(album = "") }

    /** Play all (the home page): its songs listed and playing. */
    fun playHomeMix() {
        val songs = homeMix()
        if (songs.isEmpty()) {
            status = tr("Home isn't loaded yet")
            return
        }
        val page = Screen.Songs(Screen.Kind.HomeMix, "home-mix", tr("Home mix"))
        pages[page] = songs
        playFrom(songs, 0)
        open(page)
    }

    fun playFromSearch(q: String) {
        if (q.isBlank()) {
            if (player.current != null) player.toggle() else Recent.tracks(getApplication()).takeIf { it.isNotEmpty() }?.let { playFrom(it, 0) }
            return
        }
        viewModelScope.launch {
            val found = runCatching { api.builtinSearch(q) }.getOrNull().orEmpty().ifEmpty { runCatching { api.search(q) }.getOrNull().orEmpty() }
                .filter { it.link == null }
            if (found.isEmpty()) status = "${tr("Nothing found for")} \"$q\"" else playFrom(found, 0)
        }
    }

    /** Plays row `index` of a list; the queue becomes the list's songs. */
    fun playFrom(list: List<Track>, index: Int) {
        val songs = list.filter { it.link == null }
        val start = songs.indexOfFirst { it.videoId == list[index].videoId }.coerceAtLeast(0)
        // What was played stays above, so Previous goes back to it.
        player.start(songs, start)
    }

    /** One song, and YouTube Music's radio after it. */
    fun playRadio(t: Track) {
        FeedMemory.opened(getApplication(), t)
        // What was played stays above; Up next under it is made for this song.
        player.start(listOf(t), 0)
        viewModelScope.launch {
            runCatching { com.rymplayer.data.Radio.forTrack(api, t) }.getOrNull()?.let { radio -> player.append(player.tidy(radio, t)) }
        }
    }

    /** Download connections at once (1-16) and piece size in MB (0 = open: split evenly). */
    var connections by mutableStateOf(prefs.getInt("dl_connections", 8))
        private set
    var pieceMb by mutableStateOf(prefs.getInt("dl_piece_mb", 0))
        private set

    fun nextConnections() {
        val steps = listOf(1, 2, 4, 6, 8, 10, 12, 16)
        connections = steps[(steps.indexOf(connections).coerceAtLeast(0) + 1) % steps.size]
        prefs.edit().putInt("dl_connections", connections).apply()
        com.rymplayer.playback.Streams.connections = connections
    }

    fun nextPieceSize() {
        val steps = listOf(0, 1, 2, 4, 8)
        pieceMb = steps[(steps.indexOf(pieceMb).coerceAtLeast(0) + 1) % steps.size]
        prefs.edit().putInt("dl_piece_mb", pieceMb).apply()
        com.rymplayer.playback.Streams.pieceMb = pieceMb
    }

    /** The app's words in Arabic instead of English (Library > Language). */
    fun toggleArabic() {
        I18n.arabic = !I18n.arabic
        prefs.edit().putBoolean("arabic", I18n.arabic).apply()
    }

    /** Play songs in VLC instead of the built-in player (only offered when VLC is installed). */
    var playInVlc by mutableStateOf(prefs.getBoolean("vlc", false))
        private set

    fun togglePlayInVlc() {
        playInVlc = !playInVlc
        prefs.edit().putBoolean("vlc", playInVlc).apply()
        player.useVlc = playInVlc
    }

    fun openInVlc(t: Track) = viewModelScope.launch {
        runCatching { com.rymplayer.playback.Vlc.open(getApplication(), t) }.onFailure { status = "${tr("VLC couldn't open it")}: ${it.message}" }
    }

    /** Downloads in the best quality (yt-dlp, slow on a phone) instead of the playback file. */
    /** AutoEq: the headphones whose correction is the custom EQ ("" when none). */
    var autoEqName by mutableStateOf(prefs.getString("autoeq_name", "").orEmpty())
        private set

    /** AutoEq's headphones matching [query] (on a worker thread). */
    suspend fun findHeadphones(query: String): List<com.rymplayer.data.AutoEq.Headphone> =
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.AutoEq.search(query) }

    /** The headphones' AutoEq correction becomes the custom EQ. */
    fun useHeadphones(h: com.rymplayer.data.AutoEq.Headphone) {
        viewModelScope.launch {
            val gains = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.AutoEq.bands(h) }
            if (gains == null) {
                status = tr("No headphones by that name in AutoEq")
                return@launch
            }
            changeSound(sound.copy(eqPreset = com.rymplayer.playback.Sound.PRESETS.lastIndex, eqCustom = gains))
            autoEqName = h.name
            prefs.edit().putString("autoeq_name", h.name).apply()
            status = "AutoEq: ${h.name}"
        }
    }

    /** Smart downloads: on Wi-Fi and charging, the top songs by RaM points are saved by themselves. */
    var smartDownloads by mutableStateOf(prefs.getBoolean(OfflineWorker.ON, false))
        private set

    /** How many of the top songs smart downloads keeps on the phone. */
    var smartCount by mutableStateOf(prefs.getInt(OfflineWorker.COUNT, 30))
        private set

    fun toggleSmartDownloads() {
        smartDownloads = !smartDownloads
        prefs.edit().putBoolean(OfflineWorker.ON, smartDownloads).apply()
        OfflineWorker.schedule(getApplication(), smartDownloads)
    }

    fun cycleSmartCount(step: Int = 1) {
        val steps = listOf(10, 30, 50, 100)
        smartCount = steps[(steps.indexOf(smartCount).coerceAtLeast(0) + step + steps.size) % steps.size]
        prefs.edit().putInt(OfflineWorker.COUNT, smartCount).apply()
    }

    var downloadBest by mutableStateOf(prefs.getBoolean("download_best", false))
        private set

    fun toggleDownloadQuality() {
        downloadBest = !downloadBest
        prefs.edit().putBoolean("download_best", downloadBest).apply()
    }

    /** Saves a song to Music/RymPlayer; it plays from there afterwards. */
    /** Saves the song: fast (the file playback uses) or at its best (yt-dlp), as picked; null: the setting. */
    fun download(t: Track, best: Boolean? = null) = if (com.rymplayer.data.LocalSongs.isLocal(t.videoId)) {
        status = tr("This song is already on your device")
        null
    } else downloadOnline(t, best ?: downloadBest)

    private fun downloadOnline(t: Track, best: Boolean) = viewModelScope.launch {
        if (waitsForWifi()) return@launch
        // Nothing in a download may close the app: every error ends as a message.
        launch(kotlinx.coroutines.Dispatchers.IO) { runCatching { com.rymplayer.data.RamPoints.loved(getApplication(), t, com.rymplayer.data.RamPoints.Love.Download) } }
        status = "${tr("Downloading")} \"${t.title}\"..."
        // A WorkManager job, so it finishes after RyM is swiped away, music playing or not.
        val id = DownloadWorker.start(getApplication(), t, best)
        val done = androidx.work.WorkManager.getInstance(getApplication()).getWorkInfoByIdFlow(id)
            .first { it == null || it.state.isFinished }
            ?: return@launch // the same song is already downloading
        status = when (done.state) {
            androidx.work.WorkInfo.State.SUCCEEDED -> tr("Saved to") + " " + Downloads.folderName(getApplication())
            androidx.work.WorkInfo.State.FAILED -> "${tr("Download failed")}: ${done.outputData.getString(DownloadWorker.ERROR).orEmpty()}"
            else -> tr("Download failed")
        }
    }

    /** The artist's page (every song, then albums and singles); found by name when the song lacks the id. */
    fun goArtist(t: Track) {
        if (t.artist.isBlank()) return
        val name = t.artist.substringBefore(", ")
        playerOpen = false
        t.artistId?.let { open(Screen.Songs(Screen.Kind.Artist, it, name)); return }
        status = tr("Finding the artist...")
        viewModelScope.launch {
            val id = runCatching { api.artistIdFor(name) }.getOrNull()
            if (id == null) status = tr("Artist not found") else open(Screen.Songs(Screen.Kind.Artist, id, name))
        }
    }

    /** How the liked songs batch download is going (null: not started). */
    data class Batch(val done: Int, val total: Int, val saved: Int = 0, val skipped: Int = 0, val failed: Int = 0) {
        val finished get() = done >= total
    }

    var batch by mutableStateOf<Batch?>(null)
        private set

    /** Downloads the first [limit] liked songs, one after another, skipping ones already saved. */
    fun downloadAll(limit: Int) {
        if (batch?.finished == false || !api.signedIn) return
        batch = Batch(0, 0)
        viewModelScope.launch {
            val songs = runCatching { api.playlistAll(LIKED_ID, limit) }.getOrElse {
                status = "${tr("Download failed")}: ${it.message}"
                batch = null
                return@launch
            }
            if (waitsForWifi()) {
                batch = null
                return@launch
            }
            batch = Batch(0, songs.size)
            // A WorkManager job, so it goes on after RyM is swiped away; watchBatch shows its progress.
            DownloadAllWorker.start(getApplication(), songs, downloadBest)
        }
    }

    /** The "Download all" job's progress (also one still running from before RyM was reopened). */
    private val watchBatch = viewModelScope.launch {
        androidx.work.WorkManager.getInstance(getApplication()).getWorkInfosForUniqueWorkFlow(DownloadAllWorker.NAME).collect { infos ->
            val w = infos.firstOrNull() ?: return@collect
            // A finished one from before this was opened isn't shown again.
            if (w.state.isFinished && batch == null) return@collect
            val d = if (w.state.isFinished) w.outputData else w.progress
            val total = d.getInt(DownloadAllWorker.TOTAL, -1)
            batch = when {
                total >= 0 -> Batch(d.getInt(DownloadAllWorker.DONE, 0), total, d.getInt(DownloadAllWorker.SAVED, 0), d.getInt(DownloadAllWorker.SKIPPED, 0), d.getInt(DownloadAllWorker.FAILED, 0))
                w.state.isFinished -> null
                else -> batch
            }
        }
    }

    fun toggleLike(t: Track) {
        val like = t.videoId !in liked
        setLiked(t, like)
        val app = getApplication<Application>()
        viewModelScope.launch {
            // RaM points: a like counts toward the suggestions (an unlike takes it back).
            launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.RamPoints.loved(app, t, if (like) com.rymplayer.data.RamPoints.Love.Like else com.rymplayer.data.RamPoints.Love.Unlike) }
            runCatching { api.rate(t.videoId, if (like) MusicApi.Rating.Like else MusicApi.Rating.None) }.onSuccess {
                // The PC of the same account (heard lately): its heart follows at once.
                player.pc?.let { pc -> launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.playback.Link.like(pc.ip, pc.port, t.videoId, like) } }
            }.onFailure {
                setLiked(t, !like)
                status = tr("Couldn't save the like")
            }
        }
    }

    /** A like made on the PC (it told the account): the heart here follows, and the liked songs are read again soon. */
    private fun likedElsewhere(id: String, on: Boolean) {
        localLikes[id] = on to System.currentTimeMillis()
        if (on) { if (id !in liked) liked += id } else {
            liked -= id
            for (key in likedPages()) pages[key] = pages[key].orEmpty().filter { it.videoId != id }
        }
        viewModelScope.launch {
            kotlinx.coroutines.delay(5000)
            syncLikesNow()
        }
    }

    /** Hearts and the Liked Music page follow at once. */
    private fun setLiked(t: Track, like: Boolean) {
        localLikes[t.videoId] = like to System.currentTimeMillis()
        if (like) { if (t.videoId !in liked) liked += t.videoId } else liked -= t.videoId
        for (key in likedPages()) {
            val list = pages[key].orEmpty()
            pages[key] = if (like) (if (list.none { it.videoId == t.videoId }) listOf(t) + list else list) else list.filter { it.videoId != t.videoId }
        }
    }

    fun addToPlaylist(p: Playlist, t: Track) = viewModelScope.launch {
        launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.RamPoints.loved(getApplication(), t, com.rymplayer.data.RamPoints.Love.AddToPlaylist) }
        status = runCatching { api.addToPlaylist(p.id, t.videoId) }.fold({ "${tr("Added to")} \"${p.title}\"" }, { "${tr("Couldn't add")}: ${it.message}" })
    }

    fun createPlaylist(title: String, with: Track?) = viewModelScope.launch {
        runCatching { api.createPlaylist(title) }.onSuccess { p ->
            playlists = listOf(p) + playlists
            status = "Created \"$title\""
            if (with != null) addToPlaylist(p, with)
        }.onFailure { status = tr("Couldn't create the playlist") }
    }

    private fun loadLyrics(t: Track?) {
        lyricsJob?.cancel()
        sourcesJob?.cancel()
        sourcesFor = null
        lyricsSources = emptyList()
        lookingForSources = false
        wantedSource = null
        lyrics = null
        translateJob?.cancel()
        lyricsTranslation = emptyList()
        if (t == null) return
        lyricsStatus = tr("Looking for lyrics...")
        lyricsJob = viewModelScope.launch {
            val found = findLyrics(t)
            lyrics = found
            lyricsStatus = if (found == null) tr("No lyrics for this song") else ""
            translateShown()
            // Every source is asked right away, so the source buttons switch at once.
            loadLyricsSources()
            // The next song's lyrics are ready before it starts.
            player.queue.getOrNull(player.index + 1)?.let { next ->
                if (LyricsCache.get(getApplication(), next.videoId) == null) findLyrics(next)
            }
        }
    }

    /** Saved lyrics, or LRCLIB and YouTube Music asked at once (LRCLIB's preferred: it has timing). */
    private suspend fun findLyrics(t: Track): Lyrics? {
        val ctx = getApplication<Application>()
        LyricsCache.get(ctx, t.videoId)?.let { return it.lyrics }
        // The first synced lyrics in the order LRCLIB, NetEase, KuGou (all asked at once; a later one
        // is waited for only while the earlier ones had nothing synced), then plain ones: LRCLIB's,
        // YouTube Music's, Genius's.
        return coroutineScope {
            val ytm = async { if (com.rymplayer.data.isYouTube(t.videoId)) runCatching { api.lyrics(t.videoId) }.getOrNull() else null }
            val netease = async { runCatching { LyricSources.netease(t) }.getOrNull() }
            val kugou = async { runCatching { LyricSources.kugou(t) }.getOrNull() }
            val lrc = Lrclib.find(t.title, t.artist, t.album, parseDuration(t.duration))
            val synced = lrc?.takeIf { it.synced.isNotEmpty() }
                ?: netease.await()?.takeIf { it.synced.isNotEmpty() }
                ?: kugou.await()?.takeIf { it.synced.isNotEmpty() }
            val found = synced ?: lrc ?: ytm.await() ?: netease.await() ?: kugou.await() ?: runCatching { LyricSources.genius(t) }.getOrNull()
            ytm.cancel()
            netease.cancel()
            kugou.cancel()
            LyricsCache.put(ctx, t.videoId, found)
            found
        }
    }

    /** Asks every source for the playing song's lyrics (once per song): LRCLIB's matches, NetEase, KuGou, Genius, YouTube Music. */
    fun loadLyricsSources() {
        val t = player.current ?: return
        if (sourcesFor == t.videoId) return
        sourcesFor = t.videoId
        lookingForSources = true
        sourcesJob = viewModelScope.launch {
            val found = coroutineScope {
                val lrc = async { Lrclib.all(t.title, t.artist, parseDuration(t.duration)) }
                val ytm = async { if (com.rymplayer.data.isYouTube(t.videoId)) runCatching { api.lyrics(t.videoId) }.getOrNull() else null }
                val others = listOf(
                    async { runCatching { LyricSources.netease(t) }.getOrNull() },
                    async { runCatching { LyricSources.kugou(t) }.getOrNull() },
                    async { runCatching { LyricSources.genius(t) }.getOrNull() },
                )
                // The lyrics shown now stay first, so they can be picked again.
                listOfNotNull(lyrics) + lrc.await() + others.awaitAll().filterNotNull() + listOfNotNull(ytm.await())
            }
            lyricsSources = Lrclib.distinct(found)
            lookingForSources = false
            wantedSource?.let { wantedSource = null; pickSource(it) }
        }
    }

    /** A source pill pressed before the sources were in: shown once they are. */
    private var wantedSource: String? = null

    /** A source pill: that provider's lyrics (its next version when it already shows); the sources are asked first when they aren't in. */
    fun pickSource(p: String) {
        val t = player.current ?: return
        if (sourcesFor != t.videoId || lookingForSources) {
            wantedSource = p
            loadLyricsSources()
            return
        }
        val versions = lyricsSources.filter { LyricSources.provider(it) == p }
        if (versions.isEmpty()) return
        val at = versions.indexOfFirst { it == lyrics }
        showLyricsFrom(versions[if (at < 0) 0 else (at + 1) % versions.size])
    }

    /** Shows the lyrics picked in the switcher, and keeps them for the song next time. */
    fun showLyricsFrom(l: Lyrics) {
        val t = player.current ?: return
        lyrics = l
        lyricsStatus = ""
        LyricsCache.put(getApplication(), t.videoId, l)
        translateShown()
    }

    /** English under the lines shown (Japanese songs), or nothing. */
    var lyricsTranslation by mutableStateOf<List<String>>(emptyList())
        private set

    /** Japanese lyrics with English under each line (the setting). */
    var translateLyrics by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("lyrics_translation", true))
        private set

    fun toggleTranslateLyrics() {
        translateLyrics = !translateLyrics
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("lyrics_translation", translateLyrics).apply()
        translateShown()
    }

    private var translateJob: Job? = null

    /** The lines shown in Latin letters (Japanese songs), or nothing. */
    var lyricsRomaji by mutableStateOf<List<String>>(emptyList())
        private set

    /** Japanese lyrics with romaji under each line (the setting). */
    var romajiLyrics by mutableStateOf(app.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("lyrics_romaji", false))
        private set

    fun toggleRomajiLyrics() {
        romajiLyrics = !romajiLyrics
        getApplication<Application>().getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("lyrics_romaji", romajiLyrics).apply()
        translateShown()
    }

    private var romajiJob: Job? = null

    /** The lyrics shown get their romaji: kana at once by the table, then the reading with kanji. */
    private fun romajiShown() {
        romajiJob?.cancel()
        val l = lyrics
        val lines = l?.let { com.rymplayer.data.Translate.shownLines(it) }.orEmpty()
        if (!romajiLyrics || l == null || lines.none(com.rymplayer.data.Romaji::hasKana)) {
            lyricsRomaji = emptyList()
            return
        }
        lyricsRomaji = lines.map { if (com.rymplayer.data.Romaji.hasKana(it)) com.rymplayer.data.Romaji.kana(it) else "" }
        romajiJob = viewModelScope.launch {
            val r = com.rymplayer.data.Romaji.romanize(lines)
            if (lyrics === l && r.any { it.isNotBlank() }) lyricsRomaji = r
        }
    }

    /** Up next, from the playing song on, saved as a new playlist of the account. */
    fun saveQueue(title: String) = viewModelScope.launch {
        val from = player.index.coerceAtLeast(0)
        val songs = player.queue.drop(from).filter { com.rymplayer.data.isYouTube(it.videoId) }
        status = tr("Saving the playlist...")
        runCatching {
            val p = api.createPlaylist(title)
            for (t in songs) runCatching { api.addToPlaylist(p.id, t.videoId) }
            playlists = listOf(p) + playlists
        }.onSuccess { status = "${iso(title)}: ${countOf(songs.size, "songs")}" }
            .onFailure { status = tr("Couldn't create the playlist") }
    }

    /** The lyrics shown get their English: saved with them, or looked for (the site's own, else a machine translation). */
    private fun translateShown() {
        romajiShown()
        translateJob?.cancel()
        val l = lyrics
        val t = player.current
        lyricsTranslation = if (translateLyrics) l?.translation.orEmpty() else emptyList()
        if (!translateLyrics || l == null || t == null || l.translation.isNotEmpty() || !com.rymplayer.data.Translate.wantsTranslation(l)) return
        translateJob = viewModelScope.launch {
            val tr = com.rymplayer.data.Translate.translate(t, l)
            if (tr.isNotEmpty() && lyrics === l) {
                l.translation = tr
                lyricsTranslation = tr
                LyricsCache.put(getApplication(), t.videoId, l)
            }
        }
    }

    override fun onCleared() {
        player.release()
    }
}

