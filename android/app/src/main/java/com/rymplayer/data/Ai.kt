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
        // The models are fallbacks (as of November 2026): the provider's own list is read ([models], [choose]).
        Gemini("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-3.8-flash", "Free key: aistudio.google.com/apikey", true),
        Groq("Groq", "https://api.groq.com/openai/v1", "openai/gpt-oss-120b", "Free key: console.groq.com/keys", true),
        OpenRouter("OpenRouter", "https://openrouter.ai/api/v1", "openrouter/free", "Free key: openrouter.ai/keys (models ending in :free cost nothing)", true),
        DeepSeek("DeepSeek", "https://api.deepseek.com/v1", "deepseek-flash", "Paid (cheap): platform.deepseek.com/api_keys; free through OpenRouter", true),
        Ollama("Ollama", "http://localhost:11434/v1", "", "No key: Ollama on a computer (its address in Custom)", false),
        Custom("Custom", "", "", "Any address that speaks the chat completions API", false);

        companion object {
            fun of(name: String?): Provider = entries.firstOrNull { it.name.equals(name, true) } ?: Off
        }
    }

    /** [auto]: no model picked; the newest fitting one from the provider's list (looked up again
     *  every few days, and when the provider says it's gone). */
    data class Settings(val provider: Provider, val base: String, val model: String, val key: String?, val auto: Boolean = false)

    const val KEY = "ai_key"

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE)

    /** The AI as set in the settings; null when it's off (or has no key where one is needed). */
    fun settings(ctx: Context): Settings? {
        attach(ctx)
        val p = prefs(ctx)
        val provider = Provider.of(p.getString("ai_provider", "Off"))
        if (provider == Provider.Off) return null
        val base = if (provider == Provider.Custom) p.getString("ai_base", "").orEmpty().trim().trimEnd('/') else provider.base
        if (base.isEmpty()) return null
        val key = SecureCookie.readNamed(p, KEY)
        if (provider.needsKey && key == null) return null
        val picked = p.getString("ai_model", "").orEmpty().trim()
        val auto = picked.isEmpty()
        val model = if (auto) autoModel(ctx, provider) ?: provider.model else picked
        return Settings(provider, base, model, key, auto)
    }

    // ---------------------------------------------------------------- the model

    /** The provider's models (`GET <base>/models`), their ids as the chat wants them. */
    suspend fun models(s: Settings): List<String> = withContext(Dispatchers.IO) {
        val req = Request.Builder().url("${s.base}/models").get().apply { s.key?.let { header("Authorization", "Bearer $it") } }.build()
        http.newCall(req).execute().use { r ->
            val text = r.body?.string().orEmpty()
            check(r.isSuccessful) { "${s.provider.title} ${r.code}: " + (runCatching { JSONObject(text).getJSONObject("error").getString("message") }.getOrNull() ?: "no list") }
            modelIds(JSONObject(text), s.provider)
        }
    }

    /** The provider's models, kept 10 minutes (trying model after model doesn't read the list each time). */
    @Volatile private var listed: Triple<Provider, List<String>, Long>? = null

    private suspend fun modelsKept(s: Settings): List<String> {
        listed?.let { (p, ids, at) -> if (p == s.provider && System.currentTimeMillis() - at < 600_000) return ids }
        return models(s).also { listed = Triple(s.provider, it, System.currentTimeMillis()) }
    }

    /** The ids in a `/models` answer (Gemini writes "models/<id>"; OpenRouter's free ones only). */
    fun modelIds(v: JSONObject, provider: Provider): List<String> {
        val data = v.optJSONArray("data") ?: return emptyList()
        return (0 until data.length()).mapNotNull { i ->
            val m = data.optJSONObject(i) ?: return@mapNotNull null
            val id = m.optString("id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            val pricing = m.optJSONObject("pricing")
            val free = id.endsWith(":free") || id == "openrouter/free" || (pricing?.optString("prompt") == "0" && pricing.optString("completion") == "0")
            if (provider == Provider.OpenRouter && !free) null else id.removePrefix("models/")
        }.distinct().sorted()
    }

    private fun versionOf(id: String): Double = Regex("""\d+(\.\d+)?""").find(id)?.value?.toDoubleOrNull() ?: 0.0

    /** The model to use from the provider's list: a fast general one (not for pictures, speech,
     *  embeddings or moderation), the newest of those; previews only when nothing else fits. The
     *  same as the PC's. */
    fun choose(provider: Provider, ids: List<String>): String? {
        val notForText = listOf("embed", "image", "imagen", "tts", "audio", "live", "whisper", "guard", "vision", "veo", "learnlm", "aqa", "moderation", "transcribe", "speech")
        val text = ids.filter { id -> notForText.none { id.lowercase().contains(it) } }
        fun stable(id: String) = listOf("preview", "exp", "experimental").none { id.lowercase().contains(it) }
        fun pick(want: (String) -> Boolean): String? {
            val fitting = text.filter { want(it.lowercase()) }
            val order = compareBy<String> { versionOf(it) }.thenByDescending { it.length }
            return fitting.filter(::stable).maxWithOrNull(order) ?: fitting.maxWithOrNull(order)
        }
        return when (provider) {
            // Gemini 4 Hydrogen first when the key's list has it, then the newest Flash.
            Provider.Gemini -> pick { "gemini" in it && "hydrogen" in it } ?: pick { "gemini" in it && "flash" in it && "lite" !in it } ?: pick { "gemini" in it && "flash" in it } ?: pick { "gemini" in it }
            Provider.Groq -> pick { "gpt-oss-120b" in it } ?: pick { "gpt-oss" in it } ?: pick { "llama" in it || "qwen" in it || "kimi" in it } ?: pick { true }
            Provider.OpenRouter -> text.firstOrNull { it == "openrouter/free" } ?: pick { "deepseek" in it } ?: pick { "llama" in it || "qwen" in it || "gemma" in it } ?: pick { true }
            Provider.DeepSeek -> text.firstOrNull { it == "deepseek-flash" } ?: pick { "flash" in it } ?: pick { "chat" in it || "v4" in it || "v3" in it } ?: pick { true }
            Provider.Ollama, Provider.Custom -> text.firstOrNull()
            Provider.Off -> null
        }
    }

    private const val AUTO_FOR_MS = 3 * 86_400_000L

    /** The model picked last time for [provider], while it's fresh. */
    fun autoModel(ctx: Context, provider: Provider): String? {
        val p = prefs(ctx)
        val fresh = System.currentTimeMillis() - p.getLong("ai_auto_at", 0) < AUTO_FOR_MS
        return p.getString("ai_auto_model", null)?.takeIf { fresh && p.getString("ai_auto_provider", null) == provider.name && it.isNotEmpty() }
    }

    /** The settings with the model to use: the picked one, or the newest fitting one from the
     *  provider's list (looked up when the kept one is old or gone), [avoid] left out. */
    private suspend fun resolved(ctx: Context?, s: Settings, avoid: String? = null): Settings {
        val busyOnes = busyNow()
        if (!s.auto || ctx == null || (avoid == null && autoModel(ctx, s.provider)?.let { it !in busyOnes } == true)) return s
        val chosen = runCatching { choose(s.provider, modelsKept(s).filter { it != avoid && it !in busyOnes }) }.getOrNull()
        if (chosen != null) {
            // A model picked only because the usual one is busy isn't kept as the usual one.
            if (busyOnes.isEmpty()) prefs(ctx).edit().putString("ai_auto_model", chosen).putString("ai_auto_provider", s.provider.name).putLong("ai_auto_at", System.currentTimeMillis()).apply()
            return s.copy(model = chosen)
        }
        check(s.model.isNotEmpty()) { "${s.provider.title}: no model to use" }
        return s
    }

    /** Models the provider said were too busy (503 "high demand"), until when: left alone 10 minutes. */
    private val busy = java.util.concurrent.ConcurrentHashMap<String, Long>()

    private fun busyNow(): Set<String> {
        val now = System.currentTimeMillis()
        busy.entries.removeIf { it.value < now }
        return busy.keys.toSet()
    }

    /** The provider's answer says the model is busy for now (overloaded, high demand), not gone. */
    fun modelBusy(code: Int, why: String): Boolean {
        val w = why.lowercase()
        return code == 503 || code == 529 || listOf("high demand", "overloaded", "unavailable", "try again later").any { it in w }
    }

    private class Busy(message: String) : Exception(message)

    /** The model's name in an error says it's gone (retired, renamed, not on this tier). */
    fun modelGone(code: Int, why: String): Boolean {
        val w = why.lowercase()
        return code == 404 || ("model" in w && listOf("not found", "does not exist", "decommission", "deprecated", "no longer", "not supported", "unknown", "invalid").any { it in w })
    }

    private class Gone(val code: Int, message: String) : Exception(message)

    /** The app's context for the automatic model (set when the AI is first asked). */
    @Volatile private var appContext: Context? = null

    fun attach(ctx: Context) {
        appContext = ctx.applicationContext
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

    private val http = OkHttpClient.Builder().callTimeout(60, TimeUnit.SECONDS).connectTimeout(10, TimeUnit.SECONDS).build()

    /** One question: the model's answer as text. Automatic: when the provider says the model is
     *  gone, another is picked from its list and asked once more. */
    suspend fun chat(s: Settings, system: String, user: String): String {
        val ctx = appContext
        var first = ""
        var avoid: String? = null
        var last: Exception? = null
        for (attempt in 0 until 4) {
            val cur = try { resolved(ctx, s, avoid) } catch (e: Exception) { throw last ?: e }
            if (attempt > 0 && cur.model == first) break
            if (attempt == 0) first = cur.model
            val restMs = try {
                val answer = ask(cur, system, user)
                if (attempt > 0) status = "$status · $first ${com.rymplayer.tr("was busy: another model answered")}"
                return answer
            } catch (g: Gone) {
                if (!s.auto || ctx == null) throw IllegalStateException(g.message)
                prefs(ctx).edit().remove("ai_auto_at").apply()
                last = g
                24 * 3600_000L
            } catch (b: Busy) {
                if (!s.auto || ctx == null) { delay(3000); return ask(cur, system, user) }
                last = b
                10 * 60_000L
            } catch (l: Limited) {
                val wait = limitWaitMs(l.message.orEmpty())
                if (!s.auto || ctx == null) {
                    if (wait <= 20_000) { delay(wait); return ask(cur, system, user) }
                    throw IllegalStateException(l.message)
                }
                last = l
                wait
            }
            busy[cur.model] = System.currentTimeMillis() + restMs
            avoid = cur.model
        }
        throw IllegalStateException(last?.message ?: "${s.provider.title}: no model to use")
    }

    private class Limited(message: String) : Exception(message)

    /** The answer says the free limit is used up (429, quota, rate limit). */
    fun modelLimited(code: Int, why: String): Boolean {
        val w = why.lowercase()
        return code == 429 || listOf("quota", "rate limit", "rate_limit", "resource_exhausted", "resource exhausted", "too many requests").any { it in w }
    }

    /** How long until the limit comes back (ms): the provider's own "retry in 43.2s", else a
     *  day's limit 6 hours, a minute's 1 minute. */
    fun limitWaitMs(why: String): Long {
        val w = why.lowercase()
        val m = Regex("""(?:retry in |retrydelay": ?"|try again in )(\d+(?:\.\d+)?)\s*(ms|m|h|s)?""").find(w)
        if (m != null) {
            val n = m.groupValues[1].toDouble()
            val secs = when (m.groupValues[2]) { "m" -> n * 60; "h" -> n * 3600; "ms" -> n / 1000; else -> n }
            return ((secs.coerceIn(1.0, 86_400.0) + 1) * 1000).toLong()
        }
        return if (listOf("per day", "perday", "daily", "per_day").any { it in w }) 6 * 3600_000L else 60_000L
    }

    private suspend fun ask(s: Settings, system: String, user: String): String {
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
        // Faster and lighter: little thinking (the questions are simple sorting), a short answer, and
        // JSON only when JSON is asked for. A provider that refuses one of these is asked without them.
        val extras = s.provider !in extrasOff
        val body = JSONObject()
            .put("model", s.model)
            .put("temperature", 0.3)
            .put("messages", JSONArray().put(JSONObject().put("role", "system").put("content", system)).put(JSONObject().put("role", "user").put("content", user)))
        if (extras) {
            body.put("max_tokens", 2000)
            if ("JSON" in system) body.put("response_format", JSONObject().put("type", "json_object"))
            if (s.provider == Provider.Gemini || s.provider == Provider.Groq) body.put("reasoning_effort", "low")
        }
        val req = Request.Builder().url("${s.base}/chat/completions")
            .post(body.toString().toRequestBody("application/json".toMediaType()))
            .apply { s.key?.let { header("Authorization", "Bearer $it") } }
            .apply { if (s.provider == Provider.OpenRouter) header("X-Title", "RyM") }
            .build()
        val started = System.currentTimeMillis()
        val refused = withContext(Dispatchers.IO) {
            // A timeout or a lost connection: like a busy model (the next one, or once more), with the real reason.
            val r = try { http.newCall(req).execute() } catch (e: java.io.IOException) {
                status = "${s.provider.title}: ${e.javaClass.simpleName}: ${e.message.orEmpty()}"
                throw Busy(status)
            }
            r.use {
                val text = r.body?.string().orEmpty()
                if (!r.isSuccessful) {
                    val why = runCatching { JSONObject(text).getJSONObject("error").getString("message") }.getOrNull() ?: text.take(160)
                    // One of the extras refused: never sent to this provider again, and asked at once without.
                    if (extras && r.code == 400 && refusesExtras(why)) return@withContext null
                    status = "${s.provider.title} ${r.code}: $why"
                    if (modelLimited(r.code, why)) throw Limited(status)
                    if (modelBusy(r.code, why)) throw Busy(status)
                    if (modelGone(r.code, why)) throw Gone(r.code, status)
                    error(status)
                }
                val answer = JSONObject(text).getJSONArray("choices").getJSONObject(0).getJSONObject("message").getString("content")
                status = "${s.provider.title} · ${s.model} · ${"%.1f".format((System.currentTimeMillis() - started) / 1000f)} s"
                answer
            }
        }
        if (refused == null) {
            extrasOff += s.provider
            synchronized(this) { used = (used - 1).coerceAtLeast(0); last = 0 }
            return ask(s, system, user)
        }
        return refused
    }

    /** Providers that refused the extras (thinking, length, JSON mode): asked without them. */
    private val extrasOff = java.util.Collections.synchronizedSet(HashSet<Provider>())

    /** A 400 about one of the extras. */
    fun refusesExtras(why: String): Boolean {
        val w = why.lowercase()
        return listOf("reasoning", "response_format", "max_tokens", "json_object", "unknown name", "unrecognized", "not supported", "unsupported").any { it in w }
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
        val unknown = withContext(Dispatchers.IO) { RamPoints.unknownForAi(RamPoints.load(ctx), tracks, 50) }
        // Fewer questions: when 8 or more are waiting, or 6 hours after the last time.
        val longAgo = System.currentTimeMillis() - lastKinds > 6 * 3600_000L
        if (unknown.isEmpty() || (unknown.size < 8 && !longAgo)) return
        lastKinds = System.currentTimeMillis()
        val list = JSONArray()
        for ((a, titles) in unknown) list.put(JSONObject().put("artist", a).put("titles", JSONArray(titles)))
        val found = runCatching { parseKinds(chat(s, KINDS_SYSTEM, list.toString()), unknown) }.getOrNull() ?: return
        withContext(Dispatchers.IO) { RamPoints.learnAiKinds(ctx, unknown.map { it.first }, found) }
    }

    @Volatile private var lastKinds = 0L
    @Volatile private var lastOrder = 0L

    /** Up next may be put in order now: at most once every 20 minutes. True marks this time. */
    @Synchronized
    fun mayOrder(): Boolean {
        val now = System.currentTimeMillis()
        if (now - lastOrder < 20 * 60_000L) return false
        lastOrder = now
        return true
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

    private const val PICKS_FOR_MS = 12 * 3600 * 1000L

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
