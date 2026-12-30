package com.rymplayer.playback

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player as ExoListener
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.rymplayer.data.Downloads
import com.rymplayer.data.Track
import com.rymplayer.data.MusicApi
import com.rymplayer.data.parseDuration
import com.rymplayer.data.thumbSized
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * The queue, as Compose state. Audio plays in [PlaybackService] (so it keeps going in the
 * background and shows the media notification); this drives it through a [MediaController].
 */
class Player(private val context: Context, private val scope: CoroutineScope) {
    companion object {
        /** Played songs kept above a new start, at most. */
        const val HISTORY = 100
    }

    lateinit var api: MusicApi
    /** Hand songs to VLC instead of playing them here (see [Vlc]). */
    @Volatile var useVlc = false
    var onTrackChanged: (Track?) -> Unit = {}

    val queue = mutableStateListOf<Track>()
    var index by mutableIntStateOf(-1)
        private set
    var playing by mutableStateOf(false)
        private set
    var loading by mutableStateOf(false)
        private set
    var position by mutableFloatStateOf(0f)
        private set
    var message by mutableStateOf("")

    val current: Track? get() = queue.getOrNull(index)
    val duration: Float
        get() = controller?.duration?.takeIf { it != C.TIME_UNSET && it > 0 }?.let { it / 1000f }
            ?: current?.let { parseDuration(it.duration) } ?: 0f

    private val future = MediaController.Builder(
        context,
        SessionToken(context, ComponentName(context, PlaybackService::class.java)),
    ).buildAsync()
    private var controller: MediaController? = null
    private val ready = CompletableDeferred<MediaController>()
    private var ticker: Job? = null
    private var loadJob: Job? = null

    init {
        QueueBridge.next = { next() }
        QueueBridge.prev = { prev() }
        QueueBridge.hasNext = { (index + 1 < queue.size || repeatMode == 1) && !repeatOne }
        QueueBridge.mixNext = { done -> scope.launch { done(advanceForMix()) } }
        QueueBridge.adopt = { list, at -> scope.launch { adopt(list, at) } }
        QueueBridge.playsWhole = {
            listOfNotNull(queue.getOrNull(index), queue.getOrNull(index + 1)).any { com.rymplayer.data.RamPoints.playsWhole(context, it) }
        }
        Link.pause = { pause() }
        // Seamless Music from the PC: while nothing plays here, a PC of the same account's music moves here.
        Link.listen(context) { fromPc(it) }
        watchNonMusic()
        future.addListener({
            val c = runCatching { future.get() }.getOrElse {
                ready.completeExceptionally(it)
                return@addListener
            }
            controller = c
            c.addListener(object : ExoListener.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    playing = isPlaying
                    countListening()
                    if (isPlaying) {
                        startTicker()
                        linkSnapshot()
                    } else saveSession()
                }

                override fun onPlaybackStateChanged(state: Int) {
                    if (state == ExoListener.STATE_READY && tapped > 0) {
                        android.util.Log.w("RyM", "timing: ${current?.title} started ${System.currentTimeMillis() - tapped} ms after the tap")
                        tapped = 0
                    }
                    loading = state == ExoListener.STATE_BUFFERING
                    if (state == ExoListener.STATE_ENDED) {
                        // Once per song, and only for the one playing now (a late "ended" from a
                        // song already skipped by hand must not skip the new one too).
                        val ended = controller?.currentMediaItem?.mediaId
                        if (ended != null && ended == current?.videoId && endedFor != playCount && repeatOne) {
                            // Repeat this song: from the start again.
                            controller?.seekTo(0L)
                            controller?.play()
                        } else if (ended != null && ended == current?.videoId && endedFor != playCount) {
                            endedFor = playCount
                            // Nothing after it yet: the radio is asked again and plays once it's in (see append).
                            if (index + 1 < queue.size) next() else if (repeatMode == 1 && queue.isNotEmpty()) play(0) else current?.let(::keepGoing)
                        }
                    }
                }

                override fun onPlayerError(error: PlaybackException) {
                    loading = false
                    // A cached file or link the player can't use is dropped, so the next try fetches it again.
                    current?.let {
                        Streams.forget(context, it.videoId)
                        Streams.forgetLink(it.videoId)
                    }
                    message = "${com.rymplayer.tr("Can't play")}: ${error.errorCodeName}"
                }
            })
            ready.complete(c)
        }, ContextCompat.getMainExecutor(context))
    }

    /**
     * While playing: the shown position once a second, only while the app is on screen (the
     * lyrics follow on their own, see the view model); where it is, kept every 15 seconds, and
     * listening time written once a minute, in the background too.
     */
    private fun startTicker() {
        if (ticker?.isActive == true) return
        ticker = scope.launch {
            while (isActive && controller?.isPlaying == true) {
                if (visible) position = exactPosition()
                if (System.currentTimeMillis() - sessionSavedAt > 15_000) saveSession()
                if (System.currentTimeMillis() - statsWrittenAt > 60_000) {
                    countListening()
                    com.rymplayer.data.Recent.flushListening(context)
                    statsWrittenAt = System.currentTimeMillis()
                }
                delay(if (visible) 1000 else 15_000)
            }
            position = exactPosition()
        }
    }

    /** The app is on screen (the position is shown; otherwise it isn't kept up to date). */
    var visible by mutableStateOf(true)

    /** Changes when the user seeks (the lyrics jump with it). */
    var seeks by mutableIntStateOf(0)
        private set

    /** The player's own position, in seconds. */
    fun exactPosition(): Float = (controller?.currentPosition ?: 0L) / 1000f

    /** Playback speed (1 = normal). */
    val speed: Float get() = controller?.playbackParameters?.speed ?: 1f

    /** Listening time: counted from play/pause and song changes, added to the stats in batches. */
    private var playingSince = 0L
    private var statsWrittenAt = System.currentTimeMillis()

    private fun countListening() {
        val now = System.currentTimeMillis()
        val t = current
        if (playingSince > 0 && t != null) com.rymplayer.data.Recent.listened(t, now - playingSince)
        playingSince = if (controller?.isPlaying == true) now else 0L
    }

    /** Songs played this session (Up next leaves them out). */
    val played = mutableSetOf<String>()

    /** The song left off last time and the millisecond to go on from, until it plays. */
    private var resumeAt: Pair<String, Long>? = null
    private var sessionSavedAt = 0L
    /** The queue the session file holds (its songs are written again only when it changes). */
    private var savedQueue: List<String> = emptyList()

    /**
     * What plays, where in it, and the queue around it (100 songs before, 400 after), so the
     * next start picks up there even after a crash. Written on every new song and every 3 s.
     */
    fun saveSession(atMs: Long? = null) {
        sessionSavedAt = System.currentTimeMillis()
        val i = index
        val from = (i - 100).coerceAtLeast(0)
        val to = (if (i < 0) queue.size else i + 401).coerceAtMost(queue.size)
        val songs = queue.toList().subList(from, to)
        val ms = resumeAt?.takeIf { it.first == current?.videoId }?.second ?: atMs ?: (controller?.currentPosition ?: 0L)
        val ids = songs.map { it.videoId }
        if (ids != savedQueue) {
            com.rymplayer.data.PageCache.saveTracks(context, "session", songs)
            savedQueue = ids
        }
        context.getSharedPreferences("session", Context.MODE_PRIVATE).edit()
            .putInt("index", if (i < 0) -1 else i - from).putLong("ms", ms.coerceAtLeast(0)).apply()
        linkSnapshot(ms)
    }

    /** What plays, for RyM Link (a PC on the Wi-Fi can take it over from this second). */
    private fun linkSnapshot(ms: Long = controller?.currentPosition ?: 0L) {
        Link.snapshot = if (index < 0) null else Link.Snapshot(queue.toList(), index, ms.coerceAtLeast(0), System.currentTimeMillis(), controller?.isPlaying == true, speed)
    }

    /** The last session's queue, its song paused where it was left: play goes on from there. */
    fun restoreSession() {
        if (queue.isNotEmpty()) return
        val songs = com.rymplayer.data.PageCache.loadTracks(context, "session")
        val prefs = context.getSharedPreferences("session", Context.MODE_PRIVATE)
        val i = prefs.getInt("index", -1)
        if (i !in songs.indices) return
        queue += songs
        savedQueue = songs.map { it.videoId }
        index = i
        val ms = prefs.getLong("ms", 0)
        resumeAt = songs[i].videoId to ms
        position = ms / 1000f
    }

    /** How many songs added with "Add to queue" / "Play next" wait right after the playing one. */
    var added = 0
        private set

    /** Counts play() calls, so a song's end is acted on once. */
    private var playCount = 0
    private var endedFor = -1

    /** Replaces the queue (and its history) with [list] from [start]. */
    fun setQueue(list: List<Track>, start: Int) {
        queue.clear()
        queue += list
        added = 0
        index = -1
        play(start)
    }

    /**
     * Plays [list] from [start], keeping the songs played so far (up to the playing one) above
     * it, so Previous goes back to them; the songs that were still to come are dropped.
     */
    /** The next song was picked by hand (RaM points: its minus points go). */
    var userPick = false

    /** "Prefer lossless (FLAC)": the Internet Archive's FLAC first; and whether the playing song is lossless (the gold badge). */
    var preferLossless = false
    var lossless by mutableStateOf(false)
        private set

    fun start(list: List<Track>, start: Int) {
        if (list.isEmpty()) return
        userPick = true
        val keep = (index + 1).coerceIn(0, queue.size)
        while (queue.size > keep) queue.removeAt(queue.lastIndex)
        while (queue.size > HISTORY) queue.removeAt(0)
        val at = queue.size + start.coerceIn(0, list.size - 1)
        queue += list
        added = 0
        play(at)
    }

    /** Android Auto or the assistant started [list] at [at] on the player itself: the queue becomes
     *  it (the song is already loading there), so Next and the radio go on from it. */
    fun adopt(list: List<Track>, at: Int) {
        if (list.isEmpty()) return
        queue.clear()
        queue += list
        index = at.coerceIn(0, list.lastIndex)
        added = 0
        playCount++
        position = 0f
        onTrackChanged(current)
        saveSession()
    }

    fun append(list: List<Track>) {
        queue += list.filter { t -> queue.none { it.videoId == t.videoId } }
        // The queue had run out waiting for these: go on.
        if (endedFor == playCount && index + 1 < queue.size) play(index + 1)
    }

    /** Right after the playing song (it joins the songs waiting there, before them). */
    fun playNext(t: Track) {
        if (index < 0) setQueue(listOf(t), 0) else {
            queue.add(index + 1, t)
            added++
        }
    }

    /** Right after the playing song and the songs added before it, not at the end of the queue. */
    fun addToQueue(t: Track) {
        if (index < 0) setQueue(listOf(t), 0) else {
            queue.add((index + 1 + added).coerceAtMost(queue.size), t)
            added++
        }
    }

    /** Moves row [from] to [to]; the playing song stays the playing one. */
    fun move(from: Int, to: Int) {
        if (from !in queue.indices || to !in queue.indices || from == to) return
        val t = queue.removeAt(from)
        queue.add(to, t)
        index = when {
            index == from -> to
            from < index && to >= index -> index - 1
            from > index && to <= index -> index + 1
            else -> index
        }
        added = 0
    }

    /** Mixes the songs waiting after the playing one. */
    fun shuffleUpNext() {
        if (index + 2 > queue.lastIndex) return
        val mixed = shuffledAfter(queue.toList(), index)
        for (i in index + 1 until queue.size) queue[i] = mixed[i]
        added = 0
        // RyM AI doesn't put them back in its own order.
        aiOrderWait?.cancel()
        aiOrdered += queue.drop(index + 1).map { it.videoId }
        message = com.rymplayer.tr("Up next shuffled")
        saveSession()
    }

    /** When a song was asked for, for the timing log. */
    private var tapped = 0L

    /** "Preview Drop": the song whose 15-second audition (from its best part) plays now, or null. */
    var previewing by mutableStateOf<String?>(null)
        private set
    private var previewPlayer: androidx.media3.exoplayer.ExoPlayer? = null
    private var previewJob: Job? = null
    private var resumeAfterPreview = false

    /**
     * Plays 15 seconds of [t] from its best part (SponsorBlock's highlight, else a minute in, or a
     * third in for short songs) on a player of its own; the playing song pauses and goes on after.
     * Pressed again, it stops.
     */
    fun preview(t: Track) {
        val again = previewing == t.videoId
        stopPreview()
        if (again) return
        previewing = t.videoId
        previewJob = scope.launch {
            val url = Downloads.uriForAsync(context, t.videoId)?.toString()
                ?: runCatching { Streams.playable(context, t.videoId) }.getOrNull()
            if (url == null || ".m3u8" in url) {
                previewing = null
                return@launch
            }
            val peak = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.SponsorBlock.highlight(t.videoId) }
                ?: (parseDuration(t.duration) ?: 0f).let { len -> if (len > 0f) minOf(60f, len * 0.35f) else 60f }
            if (previewing != t.videoId) return@launch
            resumeAfterPreview = controller?.isPlaying == true
            controller?.pause()
            val p = previewPlayer ?: androidx.media3.exoplayer.ExoPlayer.Builder(context)
                .setMediaSourceFactory(androidx.media3.exoplayer.source.DefaultMediaSourceFactory(androidx.media3.datasource.DefaultDataSource.Factory(context, WebDataSource.Factory())))
                .setAudioAttributes(androidx.media3.common.AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
                .build().also { previewPlayer = it }
            p.setMediaItem(MediaItem.fromUri(url), (peak * 1000).toLong())
            p.prepare()
            p.play()
            delay(15_000)
            stopPreview()
        }
    }

    /** Stops the preview; the song that was playing goes on. */
    fun stopPreview() {
        val was = previewing != null
        previewing = null
        previewJob?.cancel()
        previewJob = null
        previewPlayer?.run {
            stop()
            clearMediaItems()
        }
        if (was && resumeAfterPreview) controller?.play()
        resumeAfterPreview = false
    }

    fun play(i: Int) {
        if (previewing != null) {
            resumeAfterPreview = false
            stopPreview()
        }
        val t = queue.getOrNull(i) ?: return
        // A mix still loading its song gives way to the one picked here.
        QueueBridge.cancelMix?.invoke()
        // The song that was playing gets its listening time before the new one starts.
        countListening()
        tapped = System.currentTimeMillis()
        android.util.Log.w("RyM", "timing: play ${t.title} (${t.videoId})")
        // Moving on to the next song uses up one added song; jumping elsewhere forgets them.
        added = if (i == index + 1) (added - 1).coerceAtLeast(0) else 0
        // Another song than the one left off last time: that one's place no longer counts.
        if (resumeAt?.first != t.videoId) resumeAt = null
        // RaM points: the song that was playing gets its listening time, then this one its play.
        val left = current?.let { Triple(it, (controller?.currentPosition ?: 0L) / 1000f, duration) }
        val manual = userPick.also { userPick = false }
        val ctx = context
        scope.launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.RamPoints.movedOn(ctx, left, t, manual) }
        left?.let { skipStreak(it) }
        index = i
        playCount++
        played += t.videoId
        com.rymplayer.data.Recent.played(context, t)
        position = 0f
        // The player still holds the last song's place: the new one starts at 0.
        saveSession(0)
        controller?.stop()
        onTrackChanged(t)
        loading = true
        loadJob?.cancel()
        loadJob = scope.launch {
            // Play songs in VLC (Library setting), when it's installed; the built-in player otherwise.
            if (useVlc && Vlc.installed(context) && com.rymplayer.data.isYouTube(t.videoId)) {
                val sent = runCatching { Vlc.open(context, t) }
                    .onFailure { if (it !is kotlinx.coroutines.CancellationException) message = "VLC couldn't open it: ${it.message}" }
                loading = false
                if (sent.isSuccess) return@launch
            }
            // A downloaded song plays from Music/RymPlayer; then the Archive's FLAC when lossless is
            // preferred and it has the song; others stream (or play from the cache).
            val flac = if (preferLossless && com.rymplayer.data.isYouTube(t.videoId) && Downloads.uriForAsync(context, t.videoId) == null)
                kotlinx.coroutines.withTimeoutOrNull(8000) { kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.Lossless.find(t) } }
            else null
            lossless = flac != null
            val url = flac ?: Downloads.uriForAsync(context, t.videoId)?.toString()
                ?: runCatching { Streams.playable(context, t.videoId) }
                    // No link (no internet): the song plays from what was kept when it was heard.
                    .recoverCatching { e -> if (e is kotlinx.coroutines.CancellationException) throw e; if (CachePreference.enabled(context)) SongCache.offlineUrl(context, t.videoId) ?: throw e else throw e }
                    .onFailure { if (it !is kotlinx.coroutines.CancellationException) message = "${com.rymplayer.tr("Can't play")}: ${it.message}" }
                    .getOrNull()
            if (url == null) {
                loading = false
                return@launch
            }
            val c = runCatching { ready.await() }.getOrElse {
                loading = false
                message = "${com.rymplayer.tr("Can't start the player")}: ${it.message}"
                return@launch
            }
            if (current?.videoId != t.videoId) return@launch
            val item = mediaItem(t, url)
            // The song left off last time starts where it was (given with the song: a seek sent
            // right after loading it was lost).
            val from = resumeAt?.takeIf { it.first == t.videoId && it.second > 1000 }?.second
            resumeAt = null
            if (from != null) c.setMediaItem(item, from) else c.setMediaItem(item)
            c.prepare()
            c.play()
            // The whole song is kept for offline play while it plays.
            SongCache.keyFor(t.videoId, url)?.takeIf { CachePreference.enabled(context) && !url.startsWith("https://cache.rym/") }?.let { key ->
                val ctx = context
                scope.launch(kotlinx.coroutines.Dispatchers.IO) { SongCache.fill(ctx, key, url) }
            }
            // In the account's history, so the PC shows it too.
            reportPlay(t)
            // The next song's link is looked up while this one plays.
            Streams.prefetchLinks(queue.drop(i + 1).take(2).map { it.videoId })
            // Last song of the queue: a radio of similar songs follows it.
            keepGoing(t)
        }
    }

    /** The player's item for [t]: its link, and title, artist and cover for the notification. */
    private fun mediaItem(t: Track, url: String): MediaItem {
        val meta = MediaMetadata.Builder()
            .setTitle(t.title)
            .setArtist(t.artist)
            .apply { thumbSized(t.thumb, 544)?.let { setArtworkUri(Uri.parse(it)) } }
            .build()
        // SoundCloud's songs come in pieces (HLS).
        val hls = ".m3u8" in url
        return MediaItem.Builder().setMediaId(t.videoId).setUri(url).setMediaMetadata(meta)
            .setCustomCacheKey(SongCache.keyFor(t.videoId, url))
            .apply { if (hls) setMimeType(androidx.media3.common.MimeTypes.APPLICATION_M3U8) }.build()
    }

    /**
     * The automix moves on to the next song: its link first (nothing changes when there isn't
     * one), then the queue, the stats and the lyrics, like [play]; the service starts the song.
     */
    private suspend fun advanceForMix(): MediaItem? {
        val i = index + 1
        val t = queue.getOrNull(i) ?: return null
        if (useVlc && Vlc.installed(context)) return null
        val url = Downloads.uriForAsync(context, t.videoId)?.toString()
            ?: runCatching { Streams.playable(context, t.videoId) }.getOrNull()
            ?: (if (CachePreference.enabled(context)) SongCache.offlineUrl(context, t.videoId) else null)
            ?: return null
        if (index + 1 != i || queue.getOrNull(i)?.videoId != t.videoId) return null
        countListening()
        android.util.Log.w("RyM", "timing: mix into ${t.title} (${t.videoId})")
        added = (added - 1).coerceAtLeast(0)
        resumeAt = null
        index = i
        playCount++
        played += t.videoId
        com.rymplayer.data.Recent.played(context, t)
        position = 0f
        saveSession(0)
        onTrackChanged(t)
        Streams.prefetchLinks(queue.drop(i + 1).take(2).map { it.videoId })
        keepGoing(t)
        reportPlay(t)
        return mediaItem(t, url)
    }

    private fun reportPlay(t: Track) {
        if (!::api.isInitialized || !com.rymplayer.data.isYouTube(t.videoId)) return
        scope.launch {
            runCatching { api.reportPlay(t.videoId) }.onFailure { android.util.Log.w("RyM", "history: not reported (${it.message})") }
        }
    }

    fun pause() {
        controller?.pause()
    }

    fun toggle() {
        val c = controller ?: return
        when {
            c.isPlaying -> c.pause()
            c.playbackState != ExoListener.STATE_IDLE && c.mediaItemCount > 0 -> c.play()
            else -> play(index)
        }
    }

    fun next() {
        if (index + 1 < queue.size) play(index + 1) else if (repeatMode == 1 && queue.isNotEmpty()) play(0)
    }

    /** When Previous was last pressed: twice in a row goes back even mid-song. */
    private var lastPrev = 0L

    /**
     * Previous: back to the start of the song after its first 3 seconds; before that (or pressed
     * twice in a row), the song before it. Reads the player's own position: the shown one only
     * moves while the screen is on.
     */
    fun prev() {
        val now = System.currentTimeMillis()
        val again = now - lastPrev < 1500
        lastPrev = now
        val pos = (controller?.currentPosition ?: 0L) / 1000f
        if (index > 0 && (pos < 3f || again)) play(index - 1) else {
            seekTo(0f)
            // Back to its start by hand: a sign it's loved (RaM points).
            val t = current
            if (t != null && pos >= 3f) scope.launch(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.RamPoints.loved(context, t, com.rymplayer.data.RamPoints.Love.BackToStart) }
        }
    }

    /** The artists skipped in a row (quick skips). */
    private val skipped = mutableListOf<String>()

    /**
     * Three quick skips in a row: Up next turns to another artist: the songs coming (not the ones
     * added by hand) give way to the radio of a liked song by an artist not skipped. The same as
     * the PC's player_core::SkipStreak.
     */
    private fun skipStreak(left: Triple<Track, Float, Float>) {
        val (t, listened, length) = left
        if (!com.rymplayer.data.RamPoints.isSkip(listened, length)) {
            skipped.clear()
            return
        }
        skipped += com.rymplayer.data.RamPoints.firstArtist(t.artist)
        if (skipped.size < 3 || !::api.isInitialized) return
        val avoid = skipped.toSet()
        skipped.clear()
        val seed = likedSongs().filter { com.rymplayer.data.isYouTube(it.videoId) && com.rymplayer.data.RamPoints.firstArtist(it.artist) !in avoid }.randomOrNull() ?: return
        scope.launch {
            val radio = runCatching { com.rymplayer.data.Radio.forTrack(api, seed) }.getOrNull().orEmpty()
            val fresh = tidy(radio, seed)
            if (fresh.isEmpty()) return@launch
            val keep = (index + 1 + added).coerceAtMost(queue.size)
            while (queue.size > keep) queue.removeAt(queue.lastIndex)
            append(fresh)
            message = "${com.rymplayer.tr("New direction:")} ${seed.artist}"
        }
    }

    /** Songs like the one playing, added when the queue reaches its last song (the radio). */
    private fun keepGoing(t: Track) {
        if (index != queue.lastIndex || !::api.isInitialized) return
        scope.launch {
            runCatching { com.rymplayer.data.Radio.forTrack(api, t) }.getOrNull()?.let { radio ->
                val fresh = tidy(radio, t)
                append(fresh)
                wantAiOrder()
                // RyM AI: the radio's artists RaM points doesn't know get their kind (in the background).
                scope.launch { runCatching { com.rymplayer.data.Ai.learnKinds(context, radio) } }
            }
        }
    }

    /** RyM AI: the songs it already ordered (not asked again until few of them are left), and
     *  the wait for the playing song to play 25 seconds in a row. */
    private val aiOrdered = HashSet<String>()
    private var aiOrderWait: Job? = null

    /**
     * RyM AI: Up next got songs; it's put in order once a song has played 25 seconds in a row (not
     * while skipping through), in one question for the next 15.
     */
    private fun wantAiOrder() {
        if (!com.rymplayer.data.Ai.wants(context, "up_next") || com.rymplayer.data.Ai.settings(context) == null) return
        if (aiOrderWait?.isActive == true) return
        aiOrderWait = scope.launch {
            var forId: String? = null
            var playedFor = 0
            while (playedFor < 25) {
                delay(1000)
                val id = current?.videoId ?: return@launch
                if (id != forId) { forId = id; playedFor = 0 }
                if (playing) playedFor++
            }
            askAiOrder()
        }
    }

    /** The next 10 to 15 songs (after the next one, which may be loading) in the AI's order. Not
     *  asked while 3 or more of them were ordered before. */
    private suspend fun askAiOrder() {
        val s = com.rymplayer.data.Ai.settings(context) ?: return
        val now = current ?: return
        val start = index + 2
        if (start >= queue.size) return
        val coming = queue.drop(start)
        if (coming.count { it.videoId in aiOrdered } >= 3) return
        val batch = coming.take(com.rymplayer.data.Ai.ORDER_BATCH)
        if (batch.size < 3) return
        val recent = queue.take(index.coerceAtLeast(0)).asReversed().take(8)
        val order = runCatching { com.rymplayer.data.Ai.order(s, now, recent, batch) }.getOrNull() ?: return
        if (aiOrdered.size > 500) aiOrdered.clear()
        aiOrdered += order
        if (current?.videoId != now.videoId || index + 2 != start || start >= queue.size) return
        val tail = queue.subList(start, queue.size).toMutableList()
        val moved = order.mapNotNull { id -> tail.indexOfFirst { it.videoId == id }.takeIf { it >= 0 }?.let { tail.removeAt(it) } }
        if (moved.isEmpty()) return
        (moved + tail).forEachIndexed { i, t -> queue[start + i] = t }
    }

    /**
     * Up next for [seed] from its radio by RaM points: only its kind (Husseini brings Husseini,
     * songs bring songs), its artist and songs like it first, new songs over ones played lately,
     * nothing played or queued already.
     */
    fun tidy(radio: List<Track>, seed: Track): List<Track> {
        val heard = queue.take(index + 1).map { com.rymplayer.data.Radio.firstArtist(it.artist) }.filter { it.isNotEmpty() }.toSet()
        val queued = queue.map { it.videoId }.toSet()
        val notes = com.rymplayer.data.RamPoints.load(context)
        val out = com.rymplayer.data.RamPoints.upNext(notes, radio, seed, likedSongs(), played + queued, heard, { com.rymplayer.data.Recent.playedAt(context, it) }, learned = com.rymplayer.data.Outcomes.learned(context), uniform = { kotlin.random.Random.nextFloat() })
        com.rymplayer.data.RamPoints.save(context, notes)
        // The same song from another upload never comes twice in a row.
        return com.rymplayer.data.Radio.withoutRepeats(queue.toList(), out)
    }

    /** The PC song already taken or skipped (device, song), so it's once. */
    private var pcSeen: Pair<String, String>? = null

    /** The PC's latest note (address, port, name, song, when heard). */
    private var pcNote: PcNote? = null
    private data class PcNote(val ip: String, val port: Int, val device: String, val vid: String, val at: Long)

    /** SponsorBlock: a music video's non-music parts (intro, talk, outro) are skipped. */
    var skipNonMusic by mutableStateOf(context.getSharedPreferences("rym", Context.MODE_PRIVATE).getBoolean("sponsorblock", true))
        private set

    fun toggleSkipNonMusic() {
        skipNonMusic = !skipNonMusic
        context.getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putBoolean("sponsorblock", skipNonMusic).apply()
    }

    /** Twice a second while a song plays: its non-music parts (asked once per song) are jumped over. */
    private fun watchNonMusic() {
        scope.launch {
            var forId: String? = null
            var parts: List<Pair<Float, Float>> = emptyList()
            var placedFor: String? = null
            while (isActive) {
                delay(500)
                val id = current?.videoId
                // A long talk: it goes on from where it was stopped, and its place is kept.
                controller?.let { c ->
                    val secs = c.duration.takeIf { it > 0 }?.div(1000f) ?: return@let
                    if (id == null) return@let
                    if (placedFor != id) {
                        placedFor = id
                        com.rymplayer.data.TalkPlace.place(context, id, secs)?.let { at ->
                            seekTo(at)
                            message = "${com.rymplayer.tr("Going on from")} ${com.rymplayer.data.fmtTime(at)}"
                        }
                    } else if (c.isPlaying) com.rymplayer.data.TalkPlace.note(context, id, c.currentPosition / 1000f, secs)
                }
                if (id != forId) {
                    forId = id
                    parts = emptyList()
                    if (id != null && skipNonMusic) {
                        val found = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { com.rymplayer.data.SponsorBlock.segments(id) }
                        if (current?.videoId == id) parts = found
                    }
                }
                val c = controller ?: continue
                if (!skipNonMusic || parts.isEmpty() || !c.isPlaying) continue
                val to = com.rymplayer.data.SponsorBlock.skipTo(parts, c.currentPosition / 1000f) ?: continue
                // Once per part: a jump that doesn't land isn't tried again and again.
                parts = parts.filterNot { it.second == to }
                seekTo(to)
                message = com.rymplayer.tr("Skipped a part that isn't music (SponsorBlock)")
            }
        }
    }

    /** The computer heard last (its note), for the remote. */
    var pc by mutableStateOf<Link.PcState?>(null)
        private set

    /** "Play along": the PC's song plays here too, in step (the PC goes on playing). */
    var playAlong by mutableStateOf(false)
        private set
    private var alongPeer: Pair<String, Int>? = null

    /** Added to the PC's second while playing along (headphones and speakers lag differently). */
    var alongOffsetMs by mutableIntStateOf(context.getSharedPreferences("rym", Context.MODE_PRIVATE).getInt("along_offset_ms", 0))
        private set

    fun nudgeAlongOffset(ms: Int) {
        alongOffsetMs = (alongOffsetMs + ms).coerceIn(-1000, 1000)
        context.getSharedPreferences("rym", Context.MODE_PRIVATE).edit().putInt("along_offset_ms", alongOffsetMs).apply()
        lastFix = 0
    }

    private fun fromPc(n: Link.PcState) {
        pc = n
        // RaM points sync with the PC (at most every half hour).
        val ctx = context
        scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            runCatching { Link.syncPoints(ctx, n.ip, n.port) }
            runCatching { Link.syncTalks(ctx, n.ip, n.port) }
        }
        if (n.playing && n.videoId.isNotEmpty()) pcNote = PcNote(n.ip, n.port, n.device, n.videoId, n.at)
        if (playAlong && alongPeer == (n.ip to n.port)) follow(n)
    }

    /** The phone's remote for the PC heard last. */
    fun remote(what: String, value: Float = 0f) {
        val n = pc ?: return
        scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            if (!Link.control(n.ip, n.port, what, value)) {
                kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) { message = com.rymplayer.tr("The computer didn't answer") }
            }
        }
    }

    fun startPlayAlong() {
        val n = pc?.takeIf { it.videoId.isNotEmpty() } ?: return
        alongPeer = n.ip to n.port
        playAlong = true
        lastFix = 0
        join(n)
    }

    fun stopPlayAlong() {
        playAlong = false
        alongPeer = null
    }

    private var joining = false
    private var lastFix = 0L

    /** Plays the PC's queue from its song and second (plus the offset and a moment to start). */
    private fun join(n: Link.PcState) {
        if (joining) return
        joining = true
        scope.launch {
            val got = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { Link.pcQueue(n.ip, n.port) }
            joining = false
            if (got == null || !playAlong || alongPeer != (n.ip to n.port)) return@launch
            val (songs, current, position) = got
            resumeAt = songs[current].videoId to ((position + alongOffsetMs / 1000f + 0.4f) * 1000).toLong().coerceAtLeast(0)
            start(songs, current)
            lastFix = System.currentTimeMillis()
        }
    }

    /** Each PC note while playing along: the same song, playing or paused like it, within a third of a second. */
    private fun follow(n: Link.PcState) {
        if (n.videoId.isEmpty()) {
            stopPlayAlong()
            loadJob?.cancel()
            loading = false
            QueueBridge.cancelMix?.invoke()
            resumeAfterPreview = false
            controller?.pause()
            return
        }
        if (loading || joining) return
        if (current?.videoId != n.videoId) {
            join(n)
            return
        }
        val c = controller ?: return
        if (n.playing != c.isPlaying) {
            if (n.playing) c.play() else c.pause()
            return
        }
        if (!n.playing) return
        val now = System.currentTimeMillis()
        if (now - lastFix < 4000) return
        val want = n.positionNow(now) + alongOffsetMs / 1000f
        val here = c.currentPosition / 1000f
        if (kotlin.math.abs(want - here) > 0.35f) {
            lastFix = now
            seekTo(want + 0.05f)
        }
    }

    /** RyM was opened on the phone: if the PC is playing (heard in the last seconds) and nothing plays here, the music comes here. */
    fun takeFromPc() {
        val n = pcNote?.takeIf { System.currentTimeMillis() - it.at < 8000 } ?: return
        if (playing || loading || pcSeen == (n.device to n.vid)) return
        pcSeen = n.device to n.vid
        val (ip, port, device) = Triple(n.ip, n.port, n.device)
        scope.launch {
            val got = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { Link.takeOver(ip, port) } ?: return@launch
            val (songs, current, position) = got
            resumeAt = songs[current].videoId to (position * 1000).toLong()
            start(songs, current)
            message = "${com.rymplayer.tr("Playing here, moved from")} $device"
        }
    }

    /** Repeat: 0 off, 1 all (the list starts over at its end), 2 this song (for good, no mix). */
    var repeatMode by mutableIntStateOf(0)
    val repeatOne: Boolean get() = repeatMode == 2

    fun cycleRepeat() {
        repeatMode = (repeatMode + 1) % 3
    }

    /** The liked songs, mixed into Up next (set by the app). */
    var likedSongs: () -> List<Track> = { emptyList() }

    fun seekTo(secs: Float) {
        controller?.seekTo((secs * 1000).toLong())
        position = secs
        seeks++
        linkSnapshot((secs * 1000).toLong())
    }

    /** A song taken out of the queue, kept so Undo can put it back where it was. */
    data class Removed(val at: Int, val song: Track, val added: Boolean)

    private val removed = mutableListOf<Removed>()

    /** The notice with an Undo button ("Removed from the queue: ..."), empty for none. */
    var undoNote by mutableStateOf("")

    /** Counts the notices, so each one gets its own few seconds. */
    var undoNoteId by mutableIntStateOf(0)

    /** Like [remove], with Undo on a notice ([note]: the song's title). The same as the PC's. */
    fun take(i: Int, note: String) {
        if (i !in queue.indices || i == index) return
        val wasAdded = i > index && i <= index + added
        val song = queue[i]
        remove(i)
        removed += Removed(i, song, wasAdded)
        if (removed.size > 30) removed.removeAt(0)
        undoNote = "$note: ${song.title}"
        undoNoteId++
    }

    /** Undo: the last song taken out goes back to its place (or the end, if the queue got shorter). */
    fun undo() {
        val r = removed.removeLastOrNull() ?: return
        val at = r.at.coerceAtMost(queue.size)
        queue.add(at, r.song)
        if (index >= 0 && at <= index) index++
        else if (r.added && at <= index + added + 1) added++
        undoNote = ""
    }

    fun remove(i: Int) {
        if (i !in queue.indices || i == index) return
        queue.removeAt(i)
        if (i < index) index--
        // One of the added songs waiting after the playing one.
        if (i > index && i <= index + added) added--
    }

    fun stop() {
        controller?.stop()
        controller?.clearMediaItems()
        queue.clear()
        index = -1
        onTrackChanged(null)
    }

    /** Lets go of the service; music keeps playing if it was. */
    fun release() {
        previewPlayer?.release()
        previewPlayer = null
        saveSession()
        QueueBridge.next = null
        QueueBridge.prev = null
        QueueBridge.hasNext = null
        QueueBridge.mixNext = null
        QueueBridge.adopt = null
        QueueBridge.playsWhole = null
        Link.pause = null
        loadJob?.cancel()
        ticker?.cancel()
        MediaController.releaseFuture(future)
    }
}

/** [list] with everything after [index] in a new order. */
fun <T> shuffledAfter(list: List<T>, index: Int, random: kotlin.random.Random = kotlin.random.Random): List<T> =
    if (index + 1 >= list.size) list else list.take(index + 1) + list.drop(index + 1).shuffled(random)
