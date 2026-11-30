package com.rymplayer.data

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/**
 * RyM AI, the same as the PC's `ai`: a model the user picks (with their own key) helps RaM
 * points, asked little so a free tier lasts. Kinds (artists it knows nothing about: songs,
 * Husseini, Quran, nasheeds or talks, each asked once), Up next's order, and the "AI picks" shelf
 * (kept 6 hours). Every provider speaks OpenAI's "chat completions"; only song titles and artists
 * are sent.
 */
object Ai {
    enum class Provider(val title: String, val base: String, val model: String, val keyFrom: String, val needsKey: Boolean) {
        Off("Off", "", "", "", false),
        Gemini("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash", "Free key: aistudio.google.com/apikey", true),
        Groq("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile", "Free key: console.groq.com/keys", true),
        OpenRouter("OpenRouter", "https://openrouter.ai/api/v1", "deepseek/deepseek-chat-v3-0324:free", "Free key: openrouter.ai/keys (models ending in :free cost nothing)", true),
        DeepSeek("DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat", "Paid (cheap): platform.deepseek.com/api_keys; free through OpenRouter", true),
        Ollama("Ollama", "http://localhost:11434/v1", "llama3.2", "No key: Ollama on a computer (its address in Custom)", false),
        Custom("Custom", "", "", "Any address that speaks the chat completions API", false);

        companion object {
            fun of(name: String?): Provider = entries.firstOrNull { it.name.equals(name, true) } ?: Off
        }
    }

    data class Settings(val provider: Provider, val base: String, val model: String, val key: String?)

    const val KEY = "ai_key"

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE)

    /** The AI as set in the settings; null when it's off (or has no key where one is needed). */
    fun settings(ctx: Context): Settings? {
        val p = prefs(ctx)
        val provider = Provider.of(p.getString("ai_provider", "Off"))
        if (provider == Provider.Off) return null
        val base = if (provider == Provider.Custom) p.getString("ai_base", "").orEmpty().trim().trimEnd('/') else provider.base
        if (base.isEmpty()) return null
        val key = SecureCookie.readNamed(p, KEY)
        if (provider.needsKey && key == null) return null
        val model = p.getString("ai_model", "").orEmpty().trim().ifEmpty { provider.model }
        if (model.isEmpty()) return null
        return Settings(provider, base, model, key)
    }

    /** Which helps are on: "kinds", "up_next", "picks" (each on unless turned off). */
    fun wants(ctx: Context, what: String): Boolean = prefs(ctx).getBoolean("ai_$what", true)

    // ---------------------------------------------------------------- asking

    private const val GAP_MS = 4000L
    private const val A_DAY = 150
    private var last = 0L
    private var day = 0L
    private var used = 0

    /** How the last question went, for the settings. */
    @Volatile var status = ""
        private set

    private val http = OkHttpClient.Builder().callTimeout(40, TimeUnit.SECONDS).build()

    /** One question: the model's answer as text. */
    suspend fun chat(s: Settings, system: String, user: String): String {
        val wait = synchronized(this) {
            val today = System.currentTimeMillis() / 86_400_000
            if (day != today) { day = today; used = 0 }
            check(used < A_DAY) { "today's questions are used up ($A_DAY)" }
            used++
            val now = System.currentTimeMillis()
            val w = (last + GAP_MS - now).coerceAtLeast(0)
            last = now + w
            w
        }
        if (wait > 0) delay(wait)
        val body = JSONObject()
            .put("model", s.model)
            .put("temperature", 0.3)
            .put("messages", JSONArray().put(JSONObject().put("role", "system").put("content", system)).put(JSONObject().put("role", "user").put("content", user)))
        val req = Request.Builder().url("${s.base}/chat/completions")
            .post(body.toString().toRequestBody("application/json".toMediaType()))
            .apply { s.key?.let { header("Authorization", "Bearer $it") } }
            .apply { if (s.provider == Provider.OpenRouter) header("X-Title", "RyM") }
            .build()
        val started = System.currentTimeMillis()
        return withContext(Dispatchers.IO) {
            http.newCall(req).execute().use { r ->
                val text = r.body?.string().orEmpty()
                if (!r.isSuccessful) {
                    val why = runCatching { JSONObject(text).getJSONObject("error").getString("message") }.getOrNull() ?: text.take(160)
                    status = "${s.provider.title} ${r.code}: $why"
                    error(status)
                }
                val answer = JSONObject(text).getJSONArray("choices").getJSONObject(0).getJSONObject("message").getString("content")
                status = "${s.provider.title} · ${s.model} · ${"%.1f".format((System.currentTimeMillis() - started) / 1000f)} s"
                answer
            }
        }
    }

    /** The JSON in a model's answer (it may come in a ```json fence, or with words around it). */
    fun jsonIn(text: String): Any? {
        val t = text.trim()
        runCatching { return JSONObject(t) }
        runCatching { return JSONArray(t) }
        for ((open, close) in listOf('{' to '}', '[' to ']')) {
            val a = t.indexOf(open)
            val b = t.lastIndexOf(close)
            if (a in 0 until b) {
                val part = t.substring(a, b + 1)
                runCatching { return if (open == '{') JSONObject(part) else JSONArray(part) }
            }
        }
        return null
    }

    suspend fun test(s: Settings): String = chat(s, "You answer in one short line.", "Say: RyM is connected.").lineSequence().firstOrNull().orEmpty().take(80)

    // ---------------------------------------------------------------- kinds

    private const val KINDS_SYSTEM = "You sort music artists by the kind of audio they make. The kinds:\n" +
        "songs: any music (pop, rock, rap, electronic, Arabic, Kurdish, Turkish or Persian songs, anime, classical...)\n" +
        "husseini: Shia religious recitations (latmiyat, nawa'i, majalis, radood, Muharram and Ashura poems)\n" +
        "quran: Quran recitation\n" +
        "nasheed: Islamic nasheeds that aren't Husseini (often without instruments)\n" +
        "talk: podcasts, lectures, sermons, audiobooks, interviews\n" +
        "Use the artist's name and the song titles. Answer only JSON: {\"artist name\": \"kind\", ...}, every artist given, " +
        "\"unknown\" when you can't tell."

    fun kindOfWord(w: String): RamPoints.Kind? = when (w.trim().lowercase()) {
        "songs", "song", "music" -> RamPoints.Kind.Songs
        "husseini", "hussaini", "husaini", "latmiya", "latmiyat" -> RamPoints.Kind.Husseini
        "quran", "qur'an", "koran" -> RamPoints.Kind.Quran
        "nasheed", "nasheeds" -> RamPoints.Kind.Nasheed
        "talk", "talks", "podcast" -> RamPoints.Kind.Talk
        else -> null
    }

    /** The model's kind for each artist (as written in [artists]); left out when it can't tell. */
    fun parseKinds(answer: String, artists: List<Pair<String, List<String>>>): Map<String, RamPoints.Kind> {
        val map = jsonIn(answer) as? JSONObject ?: return emptyMap()
        val given = artists.associate { it.first.lowercase() to it.first }
        val out = HashMap<String, RamPoints.Kind>()
        for (name in map.keys()) {
            val artist = given[name.trim().lowercase()] ?: continue
            kindOfWord(map.optString(name))?.let { out[artist] = it }
        }
        return out
    }

    /** The artists of [tracks] RaM points knows nothing about get their kind (in the background). */
    suspend fun learnKinds(ctx: Context, tracks: List<Track>) {
        if (!wants(ctx, "kinds")) return
        val s = settings(ctx) ?: return
        val unknown = withContext(Dispatchers.IO) { RamPoints.unknownForAi(RamPoints.load(ctx), tracks, 30) }
        if (unknown.isEmpty()) return
        val list = JSONArray()
        for ((a, titles) in unknown) list.put(JSONObject().put("artist", a).put("titles", JSONArray(titles)))
        val found = runCatching { parseKinds(chat(s, KINDS_SYSTEM, list.toString()), unknown) }.getOrNull() ?: return
        withContext(Dispatchers.IO) { RamPoints.learnAiKinds(ctx, unknown.map { it.first }, found) }
    }

    // ---------------------------------------------------------------- up next

    private const val ORDER_SYSTEM = "You are a radio DJ. Put the candidate songs in the best order to play after the current one: " +
        "the same mood and language first, a smooth flow, never the same artist twice in a row, nothing the listener played lately, " +
        "no covers, karaoke or live copies of songs already in the list. Leave out songs that don't fit. " +
        "Answer only JSON: {\"order\": [\"id\", ...]} with at most 20 ids from the candidates."

    private fun line(t: Track) = "${t.title} — ${t.artist}"

    /** The ids in the model's order (only ids it was given, each once). */
    fun parseOrder(answer: String, ids: Collection<String>): List<String> {
        val list = when (val j = jsonIn(answer)) {
            is JSONObject -> j.optJSONArray("order")
            is JSONArray -> j
            else -> null
        } ?: return emptyList()
        val given = ids.toSet()
        return (0 until list.length()).mapNotNull { list.optString(it).takeIf { id -> id in given } }.distinct()
    }

    suspend fun order(s: Settings, now: Track, recent: List<Track>, candidates: List<Track>): List<String> {
        val user = JSONObject()
            .put("playing", line(now))
            .put("played_lately", JSONArray(recent.take(15).map(::line)))
            .put("candidates", JSONArray(candidates.take(40).map { JSONObject().put("id", it.videoId).put("song", line(it)) }))
        return parseOrder(chat(s, ORDER_SYSTEM, user.toString()), candidates.map { it.videoId })
    }

    // ---------------------------------------------------------------- AI picks

    private const val PICKS_SYSTEM = "You recommend music. From what the listener plays, suggest 12 real songs they would love " +
        "but haven't played: some lesser-known songs by artists they like, most by artists close to their taste. " +
        "Keep their language mix and the kind of audio they listen to (if they listen to Husseini recitations or Quran, suggest those kinds too, " +
        "in the share they're heard). Answer only JSON: {\"songs\": [{\"title\": \"...\", \"artist\": \"...\"}, ...]}."

    /** (title, artist) pairs from the model's answer. */
    fun parsePicks(answer: String): List<Pair<String, String>> {
        val list = when (val j = jsonIn(answer)) {
            is JSONObject -> j.optJSONArray("songs")
            is JSONArray -> j
            else -> null
        } ?: return emptyList()
        return (0 until list.length()).mapNotNull { i ->
            val o = list.optJSONObject(i) ?: return@mapNotNull null
            val title = o.optString("title").trim()
            val artist = o.optString("artist").trim()
            (title to artist).takeIf { title.isNotEmpty() && title.length < 200 && artist.length < 120 }
        }.take(16)
    }

    private const val PICKS_FOR_MS = 6 * 3600 * 1000L

    /** The "AI picks" shelf: asked at most every 6 hours, each suggestion found on YouTube Music. */
    suspend fun picks(ctx: Context, api: MusicApi): List<Track> {
        if (!wants(ctx, "picks")) return emptyList()
        val s = settings(ctx) ?: return emptyList()
        val p = prefs(ctx)
        val now = System.currentTimeMillis()
        if (now - p.getLong("ai_picks_at", 0) < PICKS_FOR_MS) {
            PageCache.loadTracks(ctx, "ai_picks").takeIf { it.isNotEmpty() }?.let { return it }
        }
        val recent = Recent.tracks(ctx)
        val favourites = Recent.favourites(ctx, 25)
        val user = JSONObject()
            .put("favourite_songs", JSONArray(favourites.map(::line)))
            .put("played_lately", JSONArray(recent.take(25).map(::line)))
        val wanted = runCatching { parsePicks(chat(s, PICKS_SYSTEM, user.toString())) }.getOrNull().orEmpty()
        val played = (recent + favourites).map { it.videoId }.toSet()
        val found = coroutineScope {
            wanted.chunked(4).flatMap { chunk ->
                chunk.map { (title, artist) ->
                    async { runCatching { api.search("$title $artist").firstOrNull { it.link == null && isYouTube(it.videoId) } }.getOrNull() }
                }.awaitAll().filterNotNull()
            }
        }.filter { it.videoId !in played }.distinctBy { it.videoId }
        if (found.isNotEmpty()) {
            PageCache.saveTracks(ctx, "ai_picks", found)
            p.edit().putLong("ai_picks_at", now).apply()
        }
        return found
    }

    /** Forgets the kept picks (the next home page asks again). */
    fun forgetPicks(ctx: Context) = prefs(ctx).edit().remove("ai_picks_at").apply()
}
