package com.rymplayer.data

import android.content.Context
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.stream.Collectors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request

/**
 * SoundCloud plugin: SoundCloud's songs searched, streamed and downloaded through its website's
 * API, with yt-dlp as the stand-in (a
 * search, or a SoundCloud link: a song, a set or an artist's page). A SoundCloud song is a
 * [Track] whose id is `sc.` and SoundCloud's number for it, the same as in the PC apps.
 */
object SoundCloud {
    const val PREFIX = "sc."

    fun isSoundCloud(id: String) = id.length > PREFIX.length && id.startsWith(PREFIX) && id.drop(PREFIX.length).all { it.isDigit() }

    /** The link yt-dlp opens for the song. */
    fun url(id: String) = "https://api.soundcloud.com/tracks/${id.removePrefix(PREFIX)}"

    /** A link anyone can open: SoundCloud's player with the song. */
    fun shareLink(id: String) = "https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/tracks/${id.removePrefix(PREFIX)}"

    /** soundcloud.com/<artist>/<song>: one song (not a set, the artist's likes or their songs). */
    fun isSong(text: String): Boolean {
        if (!isLink(text)) return false
        val uri = runCatching { java.net.URI(text.trim()) }.getOrNull() ?: return false
        if (uri.host?.startsWith("on.") == true) return false
        val parts = uri.rawPath.orEmpty().split('/').filter { it.isNotEmpty() }
        return parts.size == 2 && parts[1] !in setOf("sets", "likes", "tracks", "albums", "reposts", "popular-tracks", "followers", "following")
    }

    /** A SoundCloud page: a song, a set, an artist. */
    fun isLink(text: String): Boolean {
        val t = text.trim().removePrefix("https://").removePrefix("http://")
        return listOf("soundcloud.com/", "m.soundcloud.com/", "on.soundcloud.com/", "www.soundcloud.com/").any { t.startsWith(it) }
    }

    suspend fun search(ctx: Context, query: String): List<Track> = orYtDlp(ctx, "scsearch40:$query") { apiSearch(query) }

    /** The songs behind a SoundCloud link (the first 100 of a set or an artist's page). */
    suspend fun openLink(ctx: Context, link: String): List<Track> = orYtDlp(ctx, link.trim()) { apiOpen(link.trim()) }

    /** The song's stream (SoundCloud sends it in pieces, HLS), for the player. */
    suspend fun streamUrl(ctx: Context, id: String): String = withContext(Dispatchers.IO) {
        runCatching { stream(id).first }.getOrElse {
            android.util.Log.w("RyM", "SoundCloud link of $id failed, trying yt-dlp", it)
            YtDlp.link(ctx, url(id))
        }
    }

    /** yt-dlp when our own answer fails or is empty; its own failure doesn't hide ours. */
    private suspend fun orYtDlp(ctx: Context, what: String, ours: () -> List<Track>): List<Track> = withContext(Dispatchers.IO) {
        val own = runCatching(ours)
        own.getOrNull()?.takeIf { it.isNotEmpty() }
            ?: runCatching { tracks(Json.parseToJsonElement(YtDlp.flatJson(ctx, what))) }.getOrNull()?.takeIf { it.isNotEmpty() }
            ?: own.getOrThrow()
    }

    /** yt-dlp's answer as songs: a list's entries, or the one song a song link gives. */
    fun tracks(info: JsonElement): List<Track> {
        val owner = info.at("uploader").str.orEmpty()
        val entries = info.at("entries")
        return if (entries != null) entries.arr.mapNotNull { track(it, owner) }.take(100) else listOfNotNull(track(info, ""))
    }

    /** One song. SoundCloud Go+ songs (only a 30-second preview here) and sets are left out. */
    // SoundCloud's website API, asked directly (the same way as the PC apps); yt-dlp stands in when it fails.

    private const val API = "https://api-v2.soundcloud.com"
    private const val MOST = 100
    private val http by lazy { OkHttpClient.Builder().callTimeout(20, TimeUnit.SECONDS).build() }

    private fun request(url: String) = Request.Builder().url(url).header("User-Agent", "Mozilla/5.0").build()

    private fun bytes(url: String): ByteArray = http.newCall(request(url)).execute().use {
        check(it.isSuccessful) { "SoundCloud: HTTP ${it.code}" }
        it.body!!.bytes()
    }

    /** The id SoundCloud's own website gives every visitor, out of its page or one of its scripts. */
    fun clientIdIn(text: String): String? = listOf("\"hydratable\":\"apiClient\",\"data\":{\"id\":\"", "client_id:\"").firstNotNullOfOrNull { mark ->
        text.substringAfter(mark, "").substringBefore('"').takeIf { it.length == 32 && it.all(Char::isLetterOrDigit) }
    }

    @Volatile private var keptId: String? = null

    /** Kept for the run; [fresh]: SoundCloud refused the kept one. */
    private fun clientId(fresh: Boolean): String {
        if (!fresh) keptId?.let { return it }
        val page = String(bytes("https://soundcloud.com/"))
        val found = clientIdIn(page) ?: page.split("src=\"").drop(1).map { it.substringBefore('"') }
            .filter { it.startsWith("https://a-v2.sndcdn.com/assets/") }.asReversed()
            .firstNotNullOfOrNull { clientIdIn(String(bytes(it))) }
        return (found ?: error("SoundCloud's page has no client id")).also { keptId = it }
    }

    /** An answer from the API (a refused client id is read again once). */
    private fun get(url: String): JsonElement {
        fun ask(id: String) = http.newCall(request(url.toHttpUrl().newBuilder().addQueryParameter("client_id", id).build().toString())).execute()
        var answer = ask(clientId(false))
        if (answer.code == 401 || answer.code == 403) {
            answer.close()
            answer = ask(clientId(true))
        }
        return answer.use {
            check(it.isSuccessful) { "SoundCloud: HTTP ${it.code}" }
            Json.parseToJsonElement(it.body!!.string())
        }
    }

    private fun JsonElement.number(path: String) = (at(path) as? JsonPrimitive)?.doubleOrNull
    private fun JsonElement.id() = (at("id") as? JsonPrimitive)?.longOrNull

    /** One song from the API. Go+ previews and blocked songs are left out. */
    fun apiTrack(t: JsonElement): Track? {
        if (t.at("policy").str == "SNIP" || t.at("policy").str == "BLOCK") return null
        val secs = (t.number("full_duration") ?: t.number("duration"))?.div(1000)
        if (secs != null && secs <= 30.5) return null
        fun filled(path: String) = t.at(path).str?.takeIf { it.isNotEmpty() }
        return Track(
            videoId = "$PREFIX${t.id() ?: return null}",
            title = t.at("title").str ?: return null,
            artist = filled("publisher_metadata/artist") ?: filled("user/username").orEmpty(),
            album = "SoundCloud",
            duration = secs?.let { fmtTime(it.toFloat()) }.orEmpty(),
            thumb = (filled("artwork_url") ?: filled("user/avatar_url"))?.replace("-large.", "-t500x500."),
        )
    }

    /** A set names only its first songs in full; the rest are asked by id, 50 at a time. */
    private fun filledIn(songs: List<JsonElement>): List<JsonElement> {
        val found = songs.filter { it.at("title").str == null }.mapNotNull { it.id() }.chunked(50)
            .flatMap { get("$API/tracks?ids=${it.joinToString(",")}").arr }.associateBy { it.id() }
        return songs.map { found[it.id()] ?: it }
    }

    private fun apiSearch(query: String): List<Track> {
        val url = "$API/search/tracks".toHttpUrl().newBuilder().addQueryParameter("limit", "40").addQueryParameter("q", query).build()
        return get(url.toString()).at("collection").arr.mapNotNull(::apiTrack)
    }

    private fun apiOpen(link: String): List<Track> {
        var page = (if (link.startsWith("http")) link else "https://$link").toHttpUrl()
        // A short link from the phone app: where it leads.
        if (page.host == "on.soundcloud.com") page = http.newCall(request(page.toString())).execute().use { it.request.url }
        require(page.host in setOf("soundcloud.com", "www.soundcloud.com", "m.soundcloud.com")) { "not a SoundCloud link" }
        val clean = page.newBuilder().scheme("https").host("soundcloud.com").query(null).fragment(null).build()
        val found = get("$API/resolve".toHttpUrl().newBuilder().addQueryParameter("url", clean.toString()).build().toString())
        val songs = when (found.at("kind").str) {
            "track" -> listOf(found)
            "playlist" -> filledIn(found.at("tracks").arr.take(MOST))
            "user" -> get("$API/users/${found.id() ?: error("SoundCloud: an artist without an id")}/tracks?limit=$MOST&linked_partitioning=1").at("collection").arr
            else -> error("SoundCloud: not a song, a set or an artist")
        }
        return songs.mapNotNull(::apiTrack).take(MOST)
    }

    /** The best stream that isn't encrypted or cut short: its link-giving address, pieces (HLS) or whole, file type. */
    fun choose(t: JsonElement): Triple<String, Boolean, String>? = t.at("media/transcodings").arr
        .filter { (it.at("snipped") as? JsonPrimitive)?.booleanOrNull != true }
        .mapNotNull { x ->
            val preset = x.at("preset").str ?: return@mapNotNull null
            val protocol = x.at("format/protocol").str
            val rank = when {
                protocol == "hls" && preset.startsWith("aac_160") -> 4
                protocol == "progressive" -> 3
                protocol == "hls" && preset.startsWith("aac") -> 2
                protocol == "hls" && preset.startsWith("mp3") -> 1
                else -> return@mapNotNull null
            }
            val ext = if ("mp4" in (x.at("format/mime_type").str ?: return@mapNotNull null)) "m4a" else "mp3"
            rank to Triple(x.at("url").str ?: return@mapNotNull null, protocol == "hls", ext)
        }
        .maxByOrNull { it.first }?.second

    /** The song's audio link, whether it is a playlist of pieces, and the file type. */
    private fun stream(id: String): Triple<String, Boolean, String> {
        val song = get("$API/tracks/${id.removePrefix(PREFIX)}")
        val (link, hls, ext) = choose(song) ?: error("SoundCloud: no full stream for this song")
        val ask = link.toHttpUrl().newBuilder().addQueryParameter("track_authorization", song.at("track_authorization").str.orEmpty()).build()
        return Triple(get(ask.toString()).at("url").str ?: error("SoundCloud gave no link"), hls, ext)
    }

    /** An HLS playlist's pieces in order (the start piece first). Encrypted ones are refused. */
    fun pieces(playlist: String, base: String): List<String> {
        val root = base.toHttpUrl()
        val out = playlist.lines().map(String::trim).mapNotNull { line ->
            require(!line.startsWith("#EXT-X-KEY:") || line.startsWith("#EXT-X-KEY:METHOD=NONE")) { "SoundCloud: this song is encrypted" }
            val piece = if (line.startsWith("#EXT-X-MAP:URI=\"")) line.substringAfter('"').substringBefore('"')
                else line.takeIf { it.isNotEmpty() && !it.startsWith("#") }
            piece?.let { root.resolve(it)?.toString() }
        }
        require(out.isNotEmpty()) { "SoundCloud: an empty playlist" }
        return out
    }

    /** The song into [dir] as [name] plus its extension, without yt-dlp: pieces come eight at a time, joined in order. */
    private fun apiDownload(id: String, dir: File, name: String): File {
        val (url, hls, ext) = stream(id)
        val parts = if (hls) pieces(String(bytes(url)), url) else listOf(url)
        val part = File(dir, "$name.part")
        try {
            part.outputStream().use { out ->
                parts.chunked(8).forEach { some ->
                    some.parallelStream().map { bytes(it) }.collect(Collectors.toList()).forEach(out::write)
                }
            }
            val file = File(dir, "$name.$ext")
            check(part.renameTo(file)) { "could not keep the SoundCloud file" }
            return file
        } finally {
            part.delete()
        }
    }

    fun download(ctx: Context, id: String, dir: File): File = runCatching { apiDownload(id, dir, id) }.getOrElse {
        android.util.Log.w("RyM", "SoundCloud download of $id failed, trying yt-dlp", it)
        YtDlp.downloadAudio(ctx, url(id), dir, id)
    }

    private fun track(e: JsonElement, owner: String): Track? {
        val link = e.at("url").str ?: e.at("webpage_url").str.orEmpty()
        if ("/sets/" in link) return null
        val id = (e.at("id") as? JsonPrimitive)?.content ?: return null
        val secs = (e.at("duration") as? JsonPrimitive)?.doubleOrNull
        if (secs != null && secs <= 30.5) return null
        val thumb = e.at("thumbnails").arr.lastOrNull().at("url").str?.replace("-original.", "-t500x500.")
        val t = Track(
            videoId = "$PREFIX$id",
            title = e.at("title").str ?: return null,
            artist = e.at("artists/0").str ?: e.at("uploader").str ?: owner,
            album = "SoundCloud",
            duration = secs?.let { fmtTime(it.toFloat()) }.orEmpty(),
            thumb = thumb,
        )
        return t.takeIf { isSoundCloud(it.videoId) }
    }
}
