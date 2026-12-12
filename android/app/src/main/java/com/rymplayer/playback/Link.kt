package com.rymplayer.playback

import android.os.Handler
import android.os.Looper
import com.rymplayer.data.Track
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.floatOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URLDecoder
import java.security.MessageDigest

/**
 * RyM Link: this phone tells the PCs on its Wi-Fi what it plays, and a PC signed in to the same
 * account can take it over (the song goes on there from the same second, and the phone pauses).
 * A small JSON note by UDP broadcast every 3 seconds (port [PORT]); `GET /state` and
 * `POST /pause` on the TCP port the note gives, only with the account's key. The same as the PC
 * apps' src/link.rs.
 */
object Link {
    /** A computer's note: what it plays, where in the song (when the note came) and its volume. */
    data class PcState(
        val ip: String,
        val port: Int,
        val device: String,
        val videoId: String,
        val title: String,
        val artist: String,
        val thumb: String?,
        val playing: Boolean,
        val position: Float,
        val duration: Float,
        val volume: Float,
        /** Its "Remote from the phone" setting is on. */
        val remote: Boolean,
        val at: Long,
    ) {
        /** Where its song is now: the note's second, plus the time since while it plays. */
        fun positionNow(now: Long = System.currentTimeMillis()): Float = (position + if (playing) (now - at) / 1000f else 0f).coerceAtMost(duration.takeIf { it > 0f } ?: Float.MAX_VALUE)
    }

    const val PORT = 47811

    /** A PC's TCP port (when it had it free): with its address typed here, it's asked for its note. */
    const val PC_TCP_PORT = 47812

    /** The PC's address typed in Settings (another network, where broadcasts don't reach), or "". */
    @Volatile var pcAddress = ""

    /** What plays, as the app's player last said: the queue, the song, the second, and since when. */
    data class Snapshot(val queue: List<Track>, val index: Int, val positionMs: Long, val at: Long, val playing: Boolean, val speed: Float) {
        /** Seconds into the song now. */
        fun position(now: Long = System.currentTimeMillis()): Float =
            (positionMs + if (playing) ((now - at) * speed).toLong() else 0L) / 1000f
    }

    @Volatile var snapshot: Snapshot? = null
    /** The account's key (see [accountKey]); null while signed out (nothing is sent then). */
    @Volatile var account: String? = null
    /** Pauses the music (set by the app's player). */
    @Volatile var pause: (() -> Unit)? = null

    /** A like made on the PC (video id, liked): the heart here follows at once. */
    @Volatile var onLike: ((String, Boolean) -> Unit)? = null
    /** Music Cross Ears on (the setting): off, nothing is sent and nothing answered. */
    @Volatile var enabled = true
    /** For the RaM points sync (set by the player's service). */
    @Volatile var appContext: android.content.Context? = null

    /** When the PC's points were last fetched (at most every half hour). */
    @Volatile private var pointsAt = 0L

    /** RaM points sync: the PC's song points, merged here (the newer play wins). Blocking. */
    fun syncPoints(ctx: android.content.Context, ip: String, port: Int) {
        val now = System.currentTimeMillis()
        if (now - pointsAt < 30 * 60 * 1000L) return
        pointsAt = now
        call(ip, port, "GET", "/points")?.let { com.rymplayer.data.RamPoints.mergeScores(ctx, it) }
    }

    /** When the PC's talk places were last fetched (at most once a minute). */
    @Volatile private var talksAt = 0L

    /** Long talks: where each was stopped on the PC, merged here (the newer wins), so a talk
     *  goes on here from the same second. Blocking. */
    fun syncTalks(ctx: android.content.Context, ip: String, port: Int) {
        val now = System.currentTimeMillis()
        if (now - talksAt < 60 * 1000L) return
        talksAt = now
        call(ip, port, "GET", "/talks")?.let { com.rymplayer.data.TalkPlace.merge(ctx, it) }
    }

    /** The private playlist whose id makes the account's key: only the account sees it (a name and
     *  @handle are public, so a device on the Wi-Fi could work a key from them out). The PC's too. */
    const val KEY_PLAYLIST = "RyM Link"

    /** The key from the account's "RyM Link" playlists' ids: the smallest, so devices that each made
     *  one still agree. The same as the PC's `link::key_from_ids`. */
    fun keyFromIds(ids: List<String>): String? {
        val id = ids.map { it.removePrefix("VL") }.filter { it.isNotEmpty() }.minOrNull() ?: return null
        return MessageDigest.getInstance("SHA-256").digest("rym-link|$id".toByteArray()).take(8).joinToString("") { "%02x".format(it) }
    }

    /** The account's key: its private "RyM Link" playlist, made the first time. Kept per account
     *  ([handle]) once known, so the playlist is looked for (or made) only once on this phone. */
    // shortcut: only the library's first page is read, a continuation if a key ever goes missing there.
    suspend fun secretKey(ctx: android.content.Context, api: com.rymplayer.data.MusicApi, handle: String): String {
        // An account without an @handle: not kept, two such accounts would share it.
        if (handle.isEmpty()) return lookUpKey(api).first
        val kept = ctx.getSharedPreferences("link_key", android.content.Context.MODE_PRIVATE)
        kept.getString(handle, null)?.let { return it }
        val (key, made) = lookUpKey(api)
        // Made just now: another device may have made one at the same moment and not be listed
        // yet, so the list is read again next time instead of keeping this one for good.
        if (!made) kept.edit().putString(handle, key).apply()
        return key
    }

    /** The key, and whether this device made the playlist just now. */
    private suspend fun lookUpKey(api: com.rymplayer.data.MusicApi): Pair<String, Boolean> {
        fun find(all: List<com.rymplayer.data.Playlist>) = keyFromIds(all.filter { it.title == KEY_PLAYLIST }.map { it.id })
        find(api.libraryPlaylists())?.let { return it to false }
        val made = api.createPlaylist(KEY_PLAYLIST)
        val key = find(runCatching { api.libraryPlaylists() }.getOrDefault(emptyList())) ?: keyFromIds(listOf(made.id)) ?: error("no link key")
        return key to true
    }

    /**
     * What the notes carry in place of the key: a hash of it (the same as the PC's `link::tag`).
     * Anyone on the Wi-Fi hears the notes; with the key itself they could pause or control the music.
     */
    fun tag(key: String): String =
        MessageDigest.getInstance("SHA-256").digest("rym-tag|$key".toByteArray()).take(8).joinToString("") { "%02x".format(it) }

    /** A note's account is this one's (the PC's `link::same_account`). */
    fun sameAccount(noteAccount: String?, key: String): Boolean = key.isNotEmpty() && noteAccount == tag(key)

    /** A request's proof: a hash of the key and the request, cut to 8 bytes (the PC's `link::proof`). */
    fun proof(key: String, part: String): String =
        MessageDigest.getInstance("SHA-256").digest("rym-req|$key|$part".toByteArray()).take(8).joinToString("") { "%02x".format(it) }

    /**
     * The request ([target], as in its first line) was signed with [key] in the last two minutes (the
     * PC's `link::verified`). The key itself never goes on the Wi-Fi, only this proof.
     */
    fun verified(key: String, target: String, nowSecs: Long = System.currentTimeMillis() / 1000): Boolean {
        val at = target.lastIndexOf("&account=")
        if (key.isEmpty() || at < 0) return false
        val part = target.substring(0, at)
        val sig = target.substring(at + "&account=".length)
        val t = part.substringAfter('?', "").split('&').firstOrNull { it.startsWith("t=") }?.removePrefix("t=")?.toLongOrNull() ?: return false
        return MessageDigest.isEqual(sig.toByteArray(), proof(key, part).toByteArray()) && kotlin.math.abs(nowSecs - t) <= 120
    }

    private val seen = HashMap<String, Long>()

    /** A verified request not seen before: one copied off the Wi-Fi and sent again is refused (the PC's `link::first_time`). */
    @Synchronized fun firstTime(target: String, nowSecs: Long = System.currentTimeMillis() / 1000): Boolean {
        val at = target.lastIndexOf("&account=")
        if (at < 0) return false
        seen.entries.removeAll { nowSecs - it.value > 240 }
        return seen.put(target.substring(at + "&account=".length), nowSecs) == null
    }

    private val count = java.util.concurrent.atomic.AtomicLong()

    private fun trackJson(t: Track) = buildJsonObject {
        put("video_id", t.videoId)
        put("title", t.title)
        put("artist", t.artist)
        put("album", t.album)
        put("duration", t.duration)
        t.thumb?.let { put("thumb", it) }
    }

    fun note(device: String, port: Int): JsonObject? {
        if (!enabled) return null
        val key = account ?: return null
        val s = snapshot
        // A song only on this phone (its own files) isn't offered to the PCs: they can't play it.
        val t = s?.queue?.getOrNull(s.index)?.takeIf { com.rymplayer.data.isYouTube(it.videoId) || com.rymplayer.data.SoundCloud.isSoundCloud(it.videoId) }
        return buildJsonObject {
            put("rym", 1)
            put("kind", "phone")
            put("device", device)
            put("account", tag(key))
            put("port", port)
            put("playing", s?.playing == true && t != null)
            if (t != null) {
                put("video_id", t.videoId)
                put("title", t.title)
                put("artist", t.artist)
                t.thumb?.let { put("thumb", it) }
                put("position", s.position())
            }
        }
    }

    fun state(): JsonObject? {
        val s = snapshot?.takeIf { snap -> snap.queue.getOrNull(snap.index)?.let { !com.rymplayer.data.LocalSongs.isLocal(it.videoId) } == true } ?: return null
        // The queue around the song (100 before, 400 after), like the session file.
        val from = (s.index - 100).coerceAtLeast(0)
        val to = (s.index + 401).coerceAtMost(s.queue.size)
        return buildJsonObject {
            put("songs", buildJsonArray { s.queue.subList(from, to).forEach { add(trackJson(it)) } })
            put("current", s.index - from)
            put("position", s.position())
            put("playing", s.playing)
        }
    }

    private var running = false

    /** Sends the notes and answers the PCs, on two threads, while the service lives. */
    @Synchronized fun start(device: String) {
        if (running) return
        running = true
        val server = runCatching { ServerSocket(0) }.getOrNull() ?: return
        val main = Handler(Looper.getMainLooper())
        Thread({
            while (running) {
                val client = runCatching { server.accept() }.getOrNull() ?: break
                runCatching {
                    client.soTimeout = 3000
                    client.use { c ->
                        val line = c.getInputStream().bufferedReader().readLine().orEmpty()
                        val (method, target) = line.split(' ').let { (it.getOrNull(0) ?: "") to (it.getOrNull(1) ?: "") }
                        val query = target.substringAfter('?', "").split('&').associate {
                            it.substringBefore('=') to URLDecoder.decode(it.substringAfter('=', ""), "UTF-8")
                        }
                        val ok = enabled && account?.let { verified(it, target) } == true && firstTime(target)
                        val (code, body) = when {
                            !ok -> 403 to "{}"
                            method == "GET" && target.startsWith("/state") -> (state()?.let { 200 to it.toString() } ?: (404 to "{}"))
                            // RaM points sync: this phone's song points.
                            method == "GET" && target.startsWith("/points") -> appContext?.let { 200 to com.rymplayer.data.RamPoints.exportScores(it) } ?: (404 to "{}")
                            // Long talks: where each was stopped here, to go on there on the PC.
                            method == "GET" && target.startsWith("/talks") -> appContext?.let { 200 to com.rymplayer.data.TalkPlace.export(it) } ?: (404 to "{}")
                            // Mix Tastes: this phone's top songs by RaM points.
                            method == "GET" && target.startsWith("/top") -> appContext?.let { 200 to topJson(it) } ?: (404 to "{}")
                            method == "POST" && target.startsWith("/pause") -> {
                                main.post { pause?.invoke() }
                                200 to "{}"
                            }
                            // A like made on the PC (it told the account): the heart here follows at once.
                            method == "POST" && target.startsWith("/like") -> {
                                val id = query["video"].orEmpty()
                                if (id.isEmpty() || !id.all { it.isLetterOrDigit() || it == '-' || it == '_' }) 400 to "{}"
                                else {
                                    val on = query["on"] == "1"
                                    main.post { onLike?.invoke(id, on) }
                                    200 to "{}"
                                }
                            }
                            else -> 404 to "{}"
                        }
                        val bytes = body.toByteArray()
                        c.getOutputStream().apply {
                            write("HTTP/1.1 $code OK\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\nConnection: close\r\n\r\n".toByteArray())
                            write(bytes)
                            flush()
                        }
                    }
                }
            }
        }, "rym-link-server").apply { isDaemon = true }.start()
        Thread({
            val socket = runCatching { DatagramSocket().apply { broadcast = true } }.getOrNull() ?: return@Thread
            val everyone = InetAddress.getByName("255.255.255.255")
            while (running) {
                note(device, server.localPort)?.let { n ->
                    val bytes = n.toString().toByteArray()
                    runCatching { socket.send(DatagramPacket(bytes, bytes.size, everyone, PORT)) }
                }
                Thread.sleep(3000)
            }
            socket.close()
            server.close()
        }, "rym-link-notes").apply { isDaemon = true }.start()
    }

    fun stop() {
        running = false
    }

    private var listening = false

    /**
     * Seamless Music the other way, the remote and "Play along": a PC of the same account tells
     * what it plays (or that it's paused); [onPc] hears each note on the main thread.
     */
    @Synchronized fun listen(ctx: android.content.Context, onPc: (PcState) -> Unit) {
        if (listening) return
        listening = true
        val main = Handler(Looper.getMainLooper())
        Thread({
            // Some phones drop broadcasts on Wi-Fi without this.
            val wifi = ctx.applicationContext.getSystemService(android.content.Context.WIFI_SERVICE) as? android.net.wifi.WifiManager
            val lock = wifi?.createMulticastLock("rym-link")?.apply { setReferenceCounted(false); runCatching { acquire() } }
            val socket = runCatching {
                DatagramSocket(null).apply {
                    reuseAddress = true
                    broadcast = true
                    bind(java.net.InetSocketAddress(PORT))
                }
            }.getOrNull()
            if (socket == null) {
                listening = false
                lock?.release()
                return@Thread
            }
            val buf = ByteArray(4096)
            while (listening) {
                val packet = DatagramPacket(buf, buf.size)
                if (runCatching { socket.receive(packet) }.isFailure) break
                val note = runCatching { Json.parseToJsonElement(String(packet.data, 0, packet.length)).jsonObject }.getOrNull() ?: continue
                val ip = packet.address?.hostAddress ?: continue
                val state = pcState(note, ip) ?: continue
                main.post { onPc(state) }
            }
            socket.close()
            lock?.release()
        }, "rym-link-listen").apply { isDaemon = true }.start()
        // A PC on another network (its address typed in Settings): asked for its note every 3 s.
        Thread({
            while (listening) {
                val (ip, port) = addressOf(pcAddress) ?: (null to 0)
                if (ip != null && enabled) {
                    val note = call(ip, port, "GET", "/note")?.let { runCatching { Json.parseToJsonElement(it).jsonObject }.getOrNull() }
                    note?.let { pcState(it, ip) }?.let { s -> main.post { onPc(s) } }
                }
                Thread.sleep(3000)
            }
        }, "rym-link-address").apply { isDaemon = true }.start()
    }

    /** "192.168.100.3" or "192.168.100.3:47812" as (address, port); null when empty. */
    fun addressOf(typed: String): Pair<String, Int>? {
        val t = typed.trim().removePrefix("http://").trimEnd('/')
        if (t.isEmpty()) return null
        val port = t.substringAfterLast(':', "").toIntOrNull()
        return (if (port != null) t.substringBeforeLast(':') else t) to (port ?: PC_TCP_PORT)
    }

    /** A PC's note (by broadcast or asked for) as what it plays; null when it isn't one of this account's. */
    private fun pcState(note: JsonObject, ip: String): PcState? {
        val key = account ?: return null
        if (!enabled || note["kind"]?.jsonPrimitive?.content != "pc" || !sameAccount(note["account"]?.jsonPrimitive?.content, key)) return null
        val port = note["port"]?.jsonPrimitive?.intOrNull ?: return null
        fun str(k: String) = note[k]?.jsonPrimitive?.takeIf { it.isString }?.content.orEmpty()
        fun num(k: String) = note[k]?.jsonPrimitive?.floatOrNull ?: 0f
        return PcState(
            ip, port, str("device"), str("video_id"), str("title"), str("artist"), str("thumb").ifEmpty { null },
            note["playing"]?.jsonPrimitive?.booleanOrNull == true, num("position"), num("duration"),
            note["volume"]?.jsonPrimitive?.floatOrNull ?: 1f, note["remote"]?.jsonPrimitive?.booleanOrNull == true,
            System.currentTimeMillis(),
        )
    }

    /** One request to a PC, signed with the account's key ([query] after it, `&a=1&b=2`). Blocking. */
    private fun call(ip: String, port: Int, method: String, path: String, query: String = ""): String? {
        val key = account ?: return null
        return runCatching {
            // n: a number never used twice, so each request is told apart from a copy sent again.
            val part = "$path?t=${System.currentTimeMillis() / 1000}&n=${System.nanoTime() + count.incrementAndGet()}$query"
            val c = java.net.URL("http://$ip:$port$part&account=${proof(key, part)}").openConnection() as java.net.HttpURLConnection
            c.requestMethod = method
            c.connectTimeout = 4000
            c.readTimeout = 4000
            if (method == "POST") {
                c.doOutput = true
                c.outputStream.close()
            }
            c.inputStream.bufferedReader().use { it.readText() }.also { c.disconnect() }
        }.getOrNull()
    }

    /** A like (or unlike) made here, told to the PC so its heart follows at once. Blocking. */
    fun like(ip: String, port: Int, videoId: String, on: Boolean): Boolean =
        call(ip, port, "POST", "/like", "&video=$videoId&on=${if (on) 1 else 0}") != null

    /** This phone's top songs by RaM points (played here), for Mix Tastes. */
    fun topSongs(ctx: android.content.Context, n: Int = 25): List<Track> =
        com.rymplayer.data.RamPoints.favorites(ctx, com.rymplayer.data.Recent.tracks(ctx), n).first.map { it.first }

    private fun topJson(ctx: android.content.Context): String = buildJsonArray { topSongs(ctx).forEach { add(trackJson(it)) } }.toString()

    /** Mix Tastes: the PC's top songs by RaM points (its `/top`). Blocking. */
    fun top(ip: String, port: Int): List<Track>? {
        val text = call(ip, port, "GET", "/top") ?: return null
        return runCatching { Json.parseToJsonElement(text).jsonArray }.getOrNull()?.mapNotNull { e ->
            val o = e as? JsonObject ?: return@mapNotNull null
            val id = o["video_id"]?.jsonPrimitive?.content?.takeIf(::idFromAfar) ?: return@mapNotNull null
            fun str(k: String) = o[k]?.jsonPrimitive?.takeIf { it.isString }?.content.orEmpty()
            Track(id, str("title"), str("artist"), str("album"), str("duration"), str("thumb").ifEmpty { null })
        }
    }

    /** A song another device may hand over: a YouTube or SoundCloud id, never a file (a device faking the note could point at one). */
    fun idFromAfar(id: String): Boolean = !com.rymplayer.data.LocalSongs.isLocal(id) &&
        (com.rymplayer.data.SoundCloud.isSoundCloud(id) || (id.isNotEmpty() && id.length <= 64 && id.all { it.isLetterOrDigit() && it.code < 128 || it == '-' || it == '_' }))

    /** Mix Tastes: two devices' top songs in turn (one of mine, one of theirs), each song once (another upload counts as the same). */
    fun blend(mine: List<Track>, theirs: List<Track>): List<Track> {
        val seen = HashSet<String>()
        val out = ArrayList<Track>()
        for (i in 0 until maxOf(mine.size, theirs.size)) {
            for (t in listOfNotNull(mine.getOrNull(i), theirs.getOrNull(i))) {
                val fresh = seen.add(t.videoId)
                if (seen.add(com.rymplayer.data.Radio.sameSongKey(t)) && fresh) out += t
            }
        }
        return out
    }

    /** The remote: play, pause, toggle, next, prev, seek (seconds) or volume (0 to 1). Blocking. */
    fun control(ip: String, port: Int, what: String, value: Float = 0f): Boolean =
        call(ip, port, "POST", "/control", "&do=$what&value=$value") != null

    /** Takes the PC's music: its queue, the song in it and the second; then the PC pauses. Blocking. */
    fun takeOver(ip: String, port: Int): Triple<List<Track>, Int, Float>? {
        val got = pcQueue(ip, port) ?: return null
        call(ip, port, "POST", "/pause")
        return got
    }

    /** The PC's queue, the song in it and the second, without pausing it ("Play along"). Blocking. */
    fun pcQueue(ip: String, port: Int): Triple<List<Track>, Int, Float>? {
        val state = call(ip, port, "GET", "/state")?.let { runCatching { Json.parseToJsonElement(it).jsonObject }.getOrNull() } ?: return null
        val all = state["songs"]?.jsonArray?.mapNotNull { e ->
            val o = e.jsonObject
            val id = o["video_id"]?.jsonPrimitive?.content ?: return@mapNotNull null
            fun str(k: String) = o[k]?.jsonPrimitive?.takeIf { it.isString }?.content.orEmpty()
            Track(id, str("title"), str("artist"), str("album"), str("duration"), str("thumb").ifEmpty { null })
        }.orEmpty()
        val at = state["current"]?.jsonPrimitive?.intOrNull ?: 0
        // Only songs by id; the one playing must be one.
        if (all.getOrNull(at)?.let { idFromAfar(it.videoId) } != true) return null
        val current = all.take(at).count { idFromAfar(it.videoId) }
        val songs = all.filter { idFromAfar(it.videoId) }
        val position = state["position"]?.jsonPrimitive?.floatOrNull ?: 0f
        return Triple(songs, current, position)
    }
}
