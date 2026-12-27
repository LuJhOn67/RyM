package com.rymplayer.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

/**
 * YouTube Music's web API, signed in with the user's own browser session (the same requests the
 * music.youtube.com website makes). Without a cookie it works as a guest.
 */
class MusicApi(private val cookie: String?) {
    // HTTP/1.1: signed-in answers over HTTP/2 started breaking the connection (30 Oct 2026, seen on the PC).
    private val http = OkHttpClient.Builder().callTimeout(30, TimeUnit.SECONDS).protocols(listOf(okhttp3.Protocol.HTTP_1_1)).build()
    private val json = Json { ignoreUnknownKeys = true }
    @Volatile private var clientVersion: String? = null

    private val sapisid: String? = cookie?.split(';')?.map { it.trim() }
        ?.firstOrNull { it.startsWith("SAPISID=") || it.startsWith("__Secure-3PAPISID=") }
        ?.substringAfter('=')

    val signedIn: Boolean get() = sapisid != null

    /** The website's current client version, read from its page once. */
    private fun version(): String {
        clientVersion?.let { return it }
        val req = Request.Builder().url(ORIGIN).header("User-Agent", UA).apply { cookie?.let { header("Cookie", it) } }.build()
        val page = http.newCall(req).execute().use { it.body?.string().orEmpty() }
        val v = page.substringAfter("INNERTUBE_CLIENT_VERSION\":\"", "").substringBefore('"').ifEmpty { FALLBACK_VERSION }
        clientVersion = v
        return v
    }

    private fun authHeader(): String? {
        val s = sapisid ?: return null
        val ts = System.currentTimeMillis() / 1000
        val hash = MessageDigest.getInstance("SHA-1").digest("$ts $s $ORIGIN".toByteArray()).joinToString("") { "%02x".format(it) }
        return "SAPISIDHASH ${ts}_$hash"
    }

    private suspend fun post(endpoint: String, extra: JsonObject, query: String = ""): JsonElement = withContext(Dispatchers.IO) {
        val body = buildJsonObject {
            putJsonObject("context") {
                putJsonObject("client") {
                    put("clientName", "WEB_REMIX")
                    put("clientVersion", version())
                    put("hl", "en")
                    put("gl", "US")
                }
                putJsonObject("user") {}
            }
            extra.forEach { (k, v) -> put(k, v) }
        }
        val req = Request.Builder()
            .url("$ORIGIN/youtubei/v1/$endpoint?alt=json&prettyPrint=false$query")
            .post(body.toString().toRequestBody("application/json".toMediaType()))
            .header("User-Agent", UA)
            .header("Origin", ORIGIN)
            .header("X-Origin", ORIGIN)
            .header("X-Goog-AuthUser", "0")
            .apply {
                cookie?.let { header("Cookie", it) }
                authHeader()?.let { header("Authorization", it) }
            }
            .build()
        http.newCall(req).execute().use { resp ->
            val text = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) throw ApiException("YouTube Music answered ${resp.code}")
            json.parseToJsonElement(text)
        }
    }

    private suspend fun browse(id: String, query: String = "", params: String? = null): JsonElement =
        post("browse", buildJsonObject { put("browseId", id); params?.let { put("params", it) } }, query)

    // ------------------------------------------------------------------ pages

    /** The home feed: songs and playlist/album/mix cards, `album` = section name. Up to 6 pages. */
    suspend fun home(): List<Track> = homePaged(6).tracks

    /** The first [pages] pages of the home feed, and where the next one starts. */
    suspend fun homePaged(pages: Int): Paged {
        val out = mutableListOf<Track>()
        var page = browse("FEmusic_home")
        var token: Token? = null
        for (n in 0 until pages) {
            out += homeShelves(page)
            token = nextToken(page)
            if (n + 1 == pages) break
            page = nextPage("browse", buildJsonObject { put("browseId", "FEmusic_home") }, token ?: break)
        }
        return Paged(out, token?.let { More.Home(it) })
    }

    private fun homeShelves(page: JsonElement): List<Track> = page.findAll("musicCarouselShelfRenderer").flatMap { s ->
        val section = s.at("header/musicCarouselShelfBasicHeaderRenderer/title").runsText()
        s.at("contents").arr.mapNotNull { card(it, section) }
    }

    /**
     * Where a list's next page starts: the newer `continuationCommand` token goes in the
     * request's body, the older `nextContinuationData` one in its link.
     */
    data class Token(val value: String, val inBody: Boolean)

    /** A list that goes on, and how to get its next part. */
    sealed interface More {
        data class Search(val query: String, val token: Token) : More
        data class Browse(val token: Token) : More
        data class Home(val token: Token) : More
    }

    /** Part of a list, and where it goes on (null: that was all). */
    data class Paged(val tracks: List<Track>, val more: More?)

    private fun nextToken(page: JsonElement): Token? =
        page.findAll("continuationCommand").firstNotNullOfOrNull { it.at("token").str }?.let { Token(it, true) }
            ?: page.findAll("nextContinuationData").firstNotNullOfOrNull { it.at("continuation").str }?.let { Token(it, false) }

    private suspend fun nextPage(endpoint: String, base: JsonObject, t: Token): JsonElement =
        if (t.inBody) post(endpoint, JsonObject(base + ("continuation" to kotlinx.serialization.json.JsonPrimitive(t.value))))
        else post(endpoint, base, "&ctoken=${t.value}&continuation=${t.value}&type=next")

    /**
     * Songs found for [q] (the first page) and where the next page starts, then YouTube videos
     * (songs that are only on YouTube, not on YouTube Music), each once. Both asked at once; one
     * failing still gives the other.
     */
    suspend fun searchPaged(q: String): Paged = withYouTube(q, builtinSearchPaged(q))

    /**
     * A song only YouTube has as a video: when no song row is the one searched for (all the
     * query's words in its title and artist) and a video row is, that video goes first. The
     * same as the PC's `lead_with_video`.
     */
    /**
     * Not on YouTube Music at all, as a song or a video: the same search on all of YouTube, its
     * match first (it plays as a song like any other row). The same as the PC's search_paged.
     */
    private suspend fun withYouTube(q: String, page: Paged): Paged {
        val words = searchWords(q)
        if (words.isEmpty() || page.tracks.any { isSearched(words, it) }) return page
        val hit = kotlinx.coroutines.withTimeoutOrNull(8_000) { runCatching { youtubeSearch(q) }.getOrNull() }
            ?.firstOrNull { isSearched(words, it) } ?: return page
        return page.copy(tracks = listOf(hit) + page.tracks.filter { it.videoId != hit.videoId })
    }

    /** YouTube's own search (any upload), the first page, the way NewPipe searches. */
    private suspend fun youtubeSearch(q: String): List<Track> = withContext(Dispatchers.IO) {
        com.rymplayer.playback.Streams.initNewPipe()
        val search = org.schabi.newpipe.extractor.ServiceList.YouTube.getSearchExtractor(q, listOf("videos"), "")
        search.fetchPage()
        search.initialPage.items.filterIsInstance<org.schabi.newpipe.extractor.stream.StreamInfoItem>().mapNotNull { v ->
            val id = v.url.substringAfter("v=", "").take(11).takeIf { it.length == 11 } ?: return@mapNotNull null
            val secs = v.duration
            Track(
                videoId = id,
                title = v.name,
                artist = v.uploaderName.orEmpty(),
                duration = when {
                    secs >= 3600 -> "%d:%02d:%02d".format(secs / 3600, secs / 60 % 60, secs % 60)
                    secs > 0 -> "%d:%02d".format(secs / 60, secs % 60)
                    else -> ""
                },
                thumb = v.thumbnails.maxByOrNull { it.height }?.url,
            )
        }
    }

    private fun isSearched(words: List<String>, t: Track) = searchWords("${t.title} ${t.artist}").containsAll(words)

    private fun leadWithVideo(q: String, found: MutableList<Track>, songs: Int) {
        val words = searchWords(q)
        if (words.isEmpty()) return
        fun isIt(t: Track) = isSearched(words, t)
        if (found.take(songs).any(::isIt)) return
        val i = (songs until found.size).firstOrNull { isIt(found[it]) } ?: return
        found.add(0, found.removeAt(i))
    }

    private fun searchWords(text: String): List<String> =
        text.lowercase().map { c ->
            when (c) {
                'أ', 'إ', 'آ' -> 'ا'
                'ة' -> 'ه'
                'ى' -> 'ي'
                else -> if (c.isLetterOrDigit()) c else ' '
            }
        }.joinToString("").split(' ').filter { it.isNotEmpty() }

    /** The built-in engine's search results (InnerTube), with their next pages. */
    suspend fun builtinSearchPaged(q: String): Paged = kotlinx.coroutines.coroutineScope {
        val songs = async { runCatching { post("search", buildJsonObject { put("query", q); put("params", SONGS_FILTER) }) } }
        val videos = async { runCatching { post("search", buildJsonObject { put("query", q); put("params", VIDEOS_FILTER) }) } }
        val songPage = songs.await()
        val videoPage = videos.await()
        val found = songPage.getOrNull()?.let { songRows(it) }.orEmpty().toMutableList()
        val songCount = found.size
        val seen = found.map { it.videoId }.toHashSet()
        videoPage.getOrNull()?.let { page -> songRows(page).filter { seen.add(it.videoId) }.forEach { v -> val t = v.copy(title = Radio.cleanTitle(v.title, v.artist)); found += if (t.album.endsWith("views") || t.album.endsWith("view")) t.copy(album = "") else t } }
        leadWithVideo(q, found, songCount)
        if (found.isEmpty()) songPage.getOrThrow().also { videoPage.getOrThrow() }
        Paged(found, songPage.getOrNull()?.let { nextToken(it) }?.let { More.Search(q, it) })
    }

    /** A playlist's first page, and where the next page starts. */
    suspend fun playlistPaged(id: String): Paged {
        val page = browse(if (id.startsWith("VL")) id else "VL$id")
        return Paged(songRows(page), nextToken(page)?.let { More.Browse(it) })
    }

    /** The next part of a list that goes on. */
    suspend fun more(m: More): Paged = when (m) {
        is More.Search -> {
            val page = nextPage("search", buildJsonObject { put("query", m.query); put("params", SONGS_FILTER) }, m.token)
            Paged(songRows(page), nextToken(page)?.let { More.Search(m.query, it) })
        }
        is More.Browse -> {
            val page = nextPage("browse", JsonObject(emptyMap()), m.token)
            Paged(songRows(page), nextToken(page)?.let { More.Browse(it) })
        }
        is More.Home -> {
            val page = nextPage("browse", buildJsonObject { put("browseId", "FEmusic_home") }, m.token)
            Paged(homeShelves(page), nextToken(page)?.let { More.Home(it) })
        }
    }

    suspend fun libraryPlaylists(): List<Playlist> {
        val page = browse("FEmusic_liked_playlists")
        if (page.at("contents").toString().contains("Sign in to")) throw SignedOutException()
        return page.findAll("musicTwoRowItemRenderer").mapNotNull { r ->
            val id = r.at("navigationEndpoint/browseEndpoint/browseId").str ?: return@mapNotNull null
            if (!id.startsWith("VL") || id == "VLLM") return@mapNotNull null
            Playlist(id, r.at("title").runsText(), r.thumb())
        }
    }

    suspend fun playlist(id: String): List<Track> = songRows(browse(if (id.startsWith("VL")) id else "VL$id"))

    suspend fun album(id: String): List<Track> {
        val page = browse(id)
        val cover = page.findAll("musicThumbnailRenderer").firstOrNull()?.at("thumbnail/thumbnails").arr.lastOrNull().at("url").str
        val name = page.findAll("musicResponsiveHeaderRenderer").firstOrNull()?.at("title").runsText().orEmpty()
        return songRows(page).map { it.copy(thumb = it.thumb ?: cover, album = it.album.ifEmpty { name }, albumId = it.albumId ?: id) }
    }

    /**
     * A whole playlist, page after page, up to [limit] songs (one page is about a hundred).
     * Both ways YouTube says "next page" are followed.
     */
    suspend fun playlistAll(id: String, limit: Int): List<Track> {
        val out = LinkedHashMap<String, Track>()
        var page = browse(if (id.startsWith("VL")) id else "VL$id")
        repeat(60) {
            for (t in songRows(page)) out.putIfAbsent(t.videoId, t)
            if (out.size >= limit) return out.values.take(limit)
            val newer = page.findAll("continuationCommand").firstNotNullOfOrNull { it.at("token").str }
            val older = page.findAll("nextContinuationData").firstNotNullOfOrNull { it.at("continuation").str }
            page = when {
                newer != null -> post("browse", buildJsonObject { put("continuation", newer) })
                older != null -> post("browse", JsonObject(emptyMap()), "&ctoken=$older&continuation=$older&type=next")
                else -> return out.values.take(limit)
            }
        }
        return out.values.take(limit)
    }

    /** Views, the day it came out and the words under the video, for the player's card. */
    suspend fun details(videoId: String): SongDetails? {
        lastDetails?.let { if (it.first == videoId) return it.second }
        return songDetails(post("player", buildJsonObject { put("videoId", videoId) })).also { lastDetails = videoId to it }
    }

    /** The last answer: scrolling the card back into view doesn't ask again. */
    private var lastDetails: Pair<String, SongDetails?>? = null

    /** The artist page's header, for the player's card. */
    suspend fun artistCard(id: String): ArtistHeader? = artistHeader(browse(id))

    /**
     * An artist's whole catalogue: every song (the page's "See all" list, not just the top five),
     * then their albums and singles (each shelf's "See all" grid) to open.
     */
    suspend fun artist(id: String): List<Track> {
        val page = browse(id)
        val shelf = page.findAll("musicShelfRenderer").firstOrNull()
        val allSongs = shelf?.at("title/runs/0/navigationEndpoint/browseEndpoint/browseId").str
            ?: shelf?.at("bottomEndpoint/browseEndpoint/browseId").str
        val top = shelf?.let(::songRows).orEmpty()
        val catalogue = allSongs?.let { runCatching { playlistAll(it, 3000) }.getOrNull() }.orEmpty()
        // The most played first ("Top songs"), then the rest of their songs, each once.
        val seen = top.map { it.videoId }.toMutableSet()
        val songs = top + catalogue.filter { seen.add(it.videoId) }
        val out = songs.map { it.copy(artistId = it.artistId ?: id) }.toMutableList()
        for (carousel in page.findAll("musicCarouselShelfRenderer")) {
            val header = carousel.at("header/musicCarouselShelfBasicHeaderRenderer")
            val name = header.at("title").runsText()
            val more = header.at("moreContentButton/buttonRenderer/navigationEndpoint/browseEndpoint")
                ?: header.at("title/runs/0/navigationEndpoint/browseEndpoint")
            var cards = more?.at("browseId").str?.let { moreId ->
                runCatching { browse(moreId, params = more.at("params").str) }.getOrNull()
                    ?.findAll("musicTwoRowItemRenderer")?.mapNotNull { card(JsonObject(mapOf("musicTwoRowItemRenderer" to it)), name) }
            }.orEmpty()
            if (cards.isEmpty()) cards = carousel.at("contents").arr.mapNotNull { card(it, name) }
            // Albums, singles and EPs; not videos, playlists it's featured on, or other artists.
            out += cards.filter { it.link is Link.Album }
        }
        return out
    }

    /**
     * The artist a search is for, when the words typed are an artist's name and not a song's (the
     * same as the PC's api::artist_named): their name and channel.
     */
    suspend fun artistNamed(query: String): Pair<String, String>? {
        val page = post("search", buildJsonObject { put("query", query); put("params", ARTISTS_FILTER) })
        val row = page.findAll("musicResponsiveListItemRenderer").firstOrNull() ?: return null
        val name = row.at("flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text").runsText().orEmpty()
        val id = row.findAll("browseEndpoint").firstNotNullOfOrNull { b -> b.at("browseId").str?.takeIf { it.startsWith("UC") } } ?: return null
        return (name to id).takeIf { namesArtist(query, name) }
    }

    /** The channel of an artist known only by name (songs from radios and some lists). */
    suspend fun artistIdFor(name: String): String? {
        val first = name.substringBefore(", ")
        val page = post("search", buildJsonObject { put("query", first); put("params", ARTISTS_FILTER) })
        return page.findAll("browseEndpoint").firstNotNullOfOrNull { b ->
            b.at("browseId").str?.takeIf { it.startsWith("UC") }
        }
    }

    suspend fun search(q: String): List<Track> =
        builtinSearch(q)

    suspend fun builtinSearch(q: String): List<Track> =
        songRows(post("search", buildJsonObject { put("query", q); put("params", SONGS_FILTER) }))

    /**
     * Tells YouTube Music the song was played, so it shows in the account's history on every
     * device (the PC apps report theirs the same way). Signed in only.
     */
    suspend fun reportPlay(videoId: String) {
        if (!signedIn) return
        // YouTube wants the day the player code is from; yesterday's date works, as for the PC apps.
        val day = (System.currentTimeMillis() / 86_400_000L - 1).toInt()
        val player = post("player", buildJsonObject {
            put("videoId", videoId)
            putJsonObject("playbackContext") { putJsonObject("contentPlaybackContext") { put("signatureTimestamp", day) } }
        })
        val base = player.at("playbackTracking/videostatsPlaybackUrl/baseUrl").str ?: return
        val chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_"
        val cpn = (1..16).map { chars.random() }.joinToString("")
        val url = okhttp3.HttpUrl.Companion.run { base.toHttpUrl() }.newBuilder()
            .addQueryParameter("ver", "2").addQueryParameter("c", "WEB_REMIX").addQueryParameter("cpn", cpn).build()
        withContext(Dispatchers.IO) {
            val req = Request.Builder().url(url)
                .header("User-Agent", UA)
                .header("Origin", ORIGIN)
                .header("X-Goog-AuthUser", "0")
                .apply {
                    cookie?.let { header("Cookie", it) }
                    authHeader()?.let { header("Authorization", it) }
                }
                .build()
            http.newCall(req).execute().close()
        }
    }

    /** The signed-in account: its name, "@handle" and picture. */
    data class Account(val name: String, val handle: String, val photo: String?)

    suspend fun accountInfo(): Account? {
        val h = post("account/account_menu", buildJsonObject {}).findAll("activeAccountHeaderRenderer").firstOrNull() ?: return null
        fun text(e: kotlinx.serialization.json.JsonElement?) = e.runsText().ifEmpty { e.at("simpleText").str.orEmpty() }
        val photo = h.findAll("thumbnails").firstOrNull()?.let { it as? kotlinx.serialization.json.JsonArray }?.lastOrNull()?.at("url").str
        return Account(text(h.at("accountName")), text(h.at("channelHandle")), photo)
    }

    /** The signed-in account's name and "@handle" (for RyM Link: devices of one account find each other). */
    suspend fun account(): Pair<String, String>? = accountInfo()?.let { it.name to it.handle }

    /** A search suggestion; [forget] (it's from the account's search history) takes it off. */
    data class Suggestion(val text: String, val forget: String?) {
        val fromHistory: Boolean get() = forget != null
    }

    /**
     * YouTube Music's suggestions for what's typed so far; signed in, the account's own search
     * history comes first (the same on every device), with nothing typed too.
     */
    suspend fun searchSuggestions(input: String): List<Suggestion> {
        val page = post("music/get_search_suggestions", buildJsonObject { put("input", input) })
        val out = mutableListOf<Suggestion>()
        for (r in page.findAll("historySuggestionRenderer")) {
            val text = r.at("suggestion").runsText()
            if (text.isNotBlank()) out += Suggestion(text, r.findAll("feedbackToken").firstOrNull().str ?: "")
        }
        for (r in page.findAll("searchSuggestionRenderer")) {
            val text = r.at("suggestion").runsText()
            if (text.isNotBlank() && out.none { it.text.equals(text, ignoreCase = true) }) out += Suggestion(text, null)
        }
        return out
    }

    /** Takes a search off the account's history. */
    suspend fun forgetSearch(token: String) {
        post("feedback", buildJsonObject { put("feedbackTokens", buildJsonArray { add(kotlinx.serialization.json.JsonPrimitive(token)) }) })
    }

    /** Listening history; `album` holds the period ("Today", "Yesterday"...). */
    suspend fun history(): List<Track> = browse("FEmusic_history").findAll("musicShelfRenderer").flatMap { shelf ->
        val period = shelf.at("title").runsText()
        shelf.at("contents").arr.mapNotNull { it.at("musicResponsiveListItemRenderer")?.let(::songRow)?.copy(album = period) }
    }

    /** YouTube Music's radio for a song (the song first). */
    /** A song's radio. */
    suspend fun radio(videoId: String): List<Track> =
        builtinRadio(videoId)

    suspend fun builtinRadio(videoId: String): List<Track> =
        queue(post("next", buildJsonObject { put("videoId", videoId); put("playlistId", "RDAMVM$videoId"); put("isAudioOnly", true) }))

    suspend fun mix(playlistId: String): List<Track> =
        builtinMix(playlistId)

    suspend fun builtinMix(playlistId: String): List<Track> =
        queue(post("next", buildJsonObject { put("playlistId", playlistId); put("isAudioOnly", true) }))

    /** YouTube Music's own (unsynced) lyrics. */
    suspend fun lyrics(videoId: String): Lyrics? {
        val next = post("next", buildJsonObject { put("videoId", videoId) })
        val id = next.findAll("browseEndpoint").mapNotNull { it.at("browseId").str }.firstOrNull { it.startsWith("MPLY") } ?: return null
        val page = browse(id)
        val shelf = (page.findAll("musicDescriptionShelfRenderer") + page.findAll("descriptionShelfRenderer")).firstOrNull() ?: return null
        val text = shelf.at("description").runsText()
        if (text.isBlank()) return null
        val source = shelf.at("footer").runsText().removePrefix("Source: ").ifEmpty { "YouTube Music" }
        return Lyrics(emptyList(), text.lines(), source)
    }

    // ------------------------------------------------------------------ account actions

    suspend fun rate(videoId: String, rating: Rating) {
        val endpoint = when (rating) {
            Rating.Like -> "like/like"
            Rating.Dislike -> "like/dislike"
            Rating.None -> "like/removelike"
        }
        post(endpoint, buildJsonObject { putJsonObject("target") { put("videoId", videoId) } })
    }

    suspend fun createPlaylist(title: String): Playlist {
        val r = post("playlist/create", buildJsonObject { put("title", title); put("privacyStatus", "PRIVATE") })
        val id = r.at("playlistId").str ?: throw ApiException("No playlist id in the answer")
        return Playlist("VL$id", title)
    }

    suspend fun addToPlaylist(playlistId: String, videoId: String) {
        post("browse/edit_playlist", buildJsonObject {
            put("playlistId", playlistId.removePrefix("VL"))
            put("actions", buildJsonArray {
                add(buildJsonObject { put("action", "ACTION_ADD_VIDEO"); put("addedVideoId", videoId) })
            })
        })
    }

    // ------------------------------------------------------------------ parsing

    private fun songRows(page: JsonElement): List<Track> =
        page.findAll("musicResponsiveListItemRenderer").mapNotNull(::songRow)

    /** One song row (playlists, albums, search, history). */
    private fun songRow(r: JsonElement): Track? {
        val videoId = r.at("playlistItemData/videoId").str
            ?: r.findAll("watchEndpoint").firstNotNullOfOrNull { it.at("videoId").str }
            ?: return null
        val col = { i: Int -> r.at("flexColumns/$i/musicResponsiveListItemFlexColumnRenderer/text") }
        var artist: String? = null
        var artistId: String? = null
        var album: String? = null
        var albumId: String? = null
        var duration: String? = null
        for (i in 1..3) {
            for (run in col(i).at("runs").arr) {
                val text = run.at("text").str ?: continue
                val browse = run.at("navigationEndpoint/browseEndpoint")
                when (browse.at("browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType").str) {
                    "MUSIC_PAGE_TYPE_ARTIST", "MUSIC_PAGE_TYPE_USER_CHANNEL" -> {
                        artist = if (artist == null) text else "$artist, $text"
                        artistId = artistId ?: browse.at("browseId").str
                    }
                    "MUSIC_PAGE_TYPE_ALBUM" -> { album = text; albumId = browse.at("browseId").str }
                    else -> if (DURATION.matches(text)) duration = text
                }
            }
        }
        if (artist == null) {
            // Rows without links: "Artist • Album • 3:12".
            val parts = col(1).runsText().split(" • ")
            artist = parts.firstOrNull()
            if (album == null && parts.size > 2) album = parts[1]
        }
        duration = duration
            ?: r.at("fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text").runsText().takeIf { DURATION.matches(it) }
        return Track(
            videoId = videoId,
            title = col(0).runsText(),
            artist = artist.orEmpty(),
            album = album.orEmpty(),
            duration = duration.orEmpty(),
            thumb = r.thumb(),
            albumId = albumId,
            artistId = artistId,
        )
    }

    /** A home card: a song (plays) or a playlist/album/mix (opens). Artists are skipped. */
    private fun card(item: JsonElement, section: String): Track? {
        item.at("musicTwoRowItemRenderer")?.let { r ->
            val nav = r.at("navigationEndpoint") ?: return null
            val title = r.at("title").runsText()
            val sub = r.at("subtitle").runsText()
            val videoId = nav.at("watchEndpoint/videoId").str
            val link: Link? = when {
                videoId != null -> null
                nav.at("watchPlaylistEndpoint/playlistId").str != null -> Link.Mix(nav.at("watchPlaylistEndpoint/playlistId").str!!)
                else -> {
                    val id = nav.at("browseEndpoint/browseId").str ?: return null
                    when {
                        id.startsWith("VL") -> Link.Playlist(id)
                        id.startsWith("MPRE") -> Link.Album(id)
                        else -> return null
                    }
                }
            }
            return Track(videoId.orEmpty(), title, sub, section, thumb = r.thumb(), link = link)
        }
        val r = item.at("musicResponsiveListItemRenderer") ?: return null
        return songRow(r)?.copy(album = section)
    }

    private fun queue(next: JsonElement): List<Track> = next.findAll("playlistPanelVideoRenderer").mapNotNull { r ->
        val videoId = r.at("videoId").str ?: return@mapNotNull null
        val byline = r.at("longBylineText").runsText().split(" • ")
        val ids = r.at("longBylineText/runs").arr.mapNotNull { it.at("navigationEndpoint/browseEndpoint/browseId").str }
        Track(
            videoId = videoId,
            title = Radio.cleanTitle(r.at("title").runsText(), byline.firstOrNull().orEmpty()),
            artist = byline.firstOrNull().orEmpty(),
            album = byline.getOrNull(1).orEmpty(),
            duration = r.at("lengthText").runsText(),
            thumb = r.at("thumbnail/thumbnails").arr.lastOrNull().at("url").str,
            artistId = ids.firstOrNull { it.startsWith("UC") },
            albumId = ids.firstOrNull { it.startsWith("MPRE") },
        )
    }

    enum class Rating { Like, Dislike, None }

    companion object {
        const val ORIGIN = "https://music.youtube.com"
        private const val UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:131.0) Gecko/20100101 Firefox/131.0"
        private const val FALLBACK_VERSION = "1.20250101.01.00"
        /** The "Songs" filter of the search page. */
        private const val SONGS_FILTER = "EgWKAQIIAWoKEAkQBRAKEAMQBA=="
        private const val VIDEOS_FILTER = "EgWKAQIQAWoKEAkQChAFEAMQBA=="
        /** The "Artists" filter of the search page. */
        private const val ARTISTS_FILTER = "EgWKAQIgAWoKEAkQChAFEAMQBA=="
        private val DURATION = Regex("""^\d+(:\d\d)+$""")
    }
}

class ApiException(message: String) : Exception(message)
class SignedOutException : Exception("YouTube Music says you're signed out")

/** Every object stored under `key`, anywhere in the tree (depth-first). */
/** What the player shows about an artist. */
data class ArtistHeader(val name: String, val photo: String?, val followers: String)

fun artistHeader(page: JsonElement): ArtistHeader? {
    val h = page.at("header/musicImmersiveHeaderRenderer") ?: page.at("header/musicVisualHeaderRenderer") ?: return null
    val photo = h.at("thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").arr.lastOrNull()?.at("url").str
    val button = h.at("subscriptionButton/subscribeButtonRenderer")
    val followers = button.at("longSubscriberCountText").runsText().ifEmpty { button.at("subscriberCountText").runsText() }
    return ArtistHeader(h.at("title").runsText(), photo, followers)
}

/** What the player shows about a song. */
data class SongDetails(val views: Long, val published: String, val description: String)

fun songDetails(player: JsonElement): SongDetails? {
    val video = player.at("videoDetails")
    val views = video.at("viewCount").str?.toLongOrNull() ?: 0L
    val published = player.at("microformat/microformatDataRenderer/publishDate").str?.take(10).orEmpty()
    val description = video.at("shortDescription").str.orEmpty()
    return SongDetails(views, published, description).takeIf { views > 0 || published.isNotEmpty() || description.isNotBlank() }
}

fun JsonElement.findAll(key: String): List<JsonElement> {
    val out = mutableListOf<JsonElement>()
    fun walk(e: JsonElement) {
        when (e) {
            is JsonObject -> for ((k, v) in e) {
                if (k == key) out += v
                walk(v)
            }
            is JsonArray -> e.forEach(::walk)
            else -> {}
        }
    }
    walk(this)
    return out
}

/** A name for comparing (the same as the PC's): lower case, letters and digits, Arabic letters in one form. */
fun plainName(s: String): String = buildString {
    for (c in s.lowercase()) {
        when {
            c == 'أ' || c == 'إ' || c == 'آ' -> append('ا')
            c == 'ة' -> append('ه')
            c == 'ى' -> append('ي')
            c in '\u064B'..'\u065F' || c == 'ـ' -> {}
            c.isLetterOrDigit() -> append(c)
        }
    }
}

/** The words typed name this artist: the same name, or its start, not more than the name. */
fun namesArtist(query: String, artist: String): Boolean {
    val q = plainName(query)
    val a = plainName(artist)
    return q.isNotEmpty() && (q == a || (q.length >= 4 && a.startsWith(q)))
}
