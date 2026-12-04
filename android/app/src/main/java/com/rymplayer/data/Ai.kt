package com.rymplayer.data

import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * RyM AI, the same as the PC's `ai`: a model the user picks (with their own key) helps RaM
 * points, built to cost as few questions and words as possible so a free tier lasts.
 *
 * - Kinds: artists nothing local can tell wait in a queue and go in one question (20 to 30, or
 *   after 10 minutes); the answers are kept for good (an artist is asked once, ever).
 * - Up next: the next 10 to 15 songs ordered in one question, after the song has played 25
 *   seconds, and not again until that ordered batch is nearly used.
 * - AI picks: shown at once from what's kept; asked again in the background (when the home page
 *   opens) once a day at most.
 * - Small questions: numbered lines, one-letter codes (`{"1":"H"}`), number lists (`[3,1,2]`).
 * - Limits: one question every 20 seconds; the light model for routine questions; a busy (503) or
 *   out-of-limit (429) model gets one other model after a short wait, then every background
 *   question stops for 12 minutes (RaM points goes on alone).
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

    /** [auto]: no model picked; the fitting ones from the provider's list (a light one for the
     *  routine questions), looked up again every few days and when one is gone. */
    data class Settings(val provider: Provider, val base: String, val model: String, val key: String?, val auto: Boolean = false)

    /** What a question is for: the light model for sorting and ordering, the main one for picks. */
    enum class Tier { Light, Main }

    const val KEY = "ai_key"

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE)

    /** The app's context (for the automatic model), set when the settings are first read. */
    @Volatile private var appContext: Context? = null

    /** Background work of its own (the picks' refresh). */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** The AI as set in the settings; null when it's off (or has no key where one is needed). */
    fun settings(ctx: Context): Settings? {
        appContext = ctx.applicationContext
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

    /** Which helps are on: "kinds", "up_next", "picks" (each on unless turned off). */
    fun wants(ctx: Context, what: String): Boolean = prefs(ctx).getBoolean("ai_$what", true)

    private val http = OkHttpClient.Builder().callTimeout(60, TimeUnit.SECONDS).connectTimeout(10, TimeUnit.SECONDS).build()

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

    /** The provider's models, kept 10 minutes. */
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

    private val notForText = listOf("embed", "image", "imagen", "tts", "audio", "live", "whisper", "guard", "vision", "veo", "learnlm", "aqa", "moderation", "transcribe", "speech")

    /** The newest text model a test fits, stable ones before previews. */
    private fun pick(ids: List<String>, want: (String) -> Boolean): String? {
        val fitting = ids.filter { id -> notForText.none { id.lowercase().contains(it) } && want(id.lowercase()) }
        val order = compareBy<String> { versionOf(it) }.thenByDescending { it.length }
        val stable = fitting.filter { id -> listOf("preview", "exp", "experimental").none { id.lowercase().contains(it) } }
        return stable.maxWithOrNull(order) ?: fitting.maxWithOrNull(order)
    }

    /** The main model from the provider's list (the same as the PC's). */
    fun choose(provider: Provider, ids: List<String>): String? = when (provider) {
        // Gemini 4 Hydrogen first when the key's list has it, then the newest Flash.
        Provider.Gemini -> pick(ids) { "gemini" in it && "hydrogen" in it } ?: pick(ids) { "gemini" in it && "flash" in it && "lite" !in it }
            ?: pick(ids) { "gemini" in it && "flash" in it } ?: pick(ids) { "gemini" in it }
        Provider.Groq -> pick(ids) { "gpt-oss-120b" in it } ?: pick(ids) { "gpt-oss" in it } ?: pick(ids) { "llama" in it || "qwen" in it || "kimi" in it } ?: pick(ids) { true }
        Provider.OpenRouter -> ids.firstOrNull { it == "openrouter/free" } ?: pick(ids) { "deepseek" in it } ?: pick(ids) { "llama" in it || "qwen" in it || "gemma" in it } ?: pick(ids) { true }
        Provider.DeepSeek -> ids.firstOrNull { it == "deepseek-flash" } ?: pick(ids) { "flash" in it } ?: pick(ids) { "chat" in it || "v4" in it || "v3" in it } ?: pick(ids) { true }
        Provider.Ollama, Provider.Custom -> ids.firstOrNull()
        Provider.Off -> null
    }

    /** The light model for the routine questions (Flash-Lite, gpt-oss-20b...), else the main one. */
    fun chooseLight(provider: Provider, ids: List<String>): String? {
        val light = when (provider) {
            Provider.Gemini -> pick(ids) { "gemini" in it && "flash-lite" in it }
            Provider.Groq -> pick(ids) { "gpt-oss-20b" in it } ?: pick(ids) { "instant" in it || "8b" in it }
            else -> null
        }
        return light ?: choose(provider, ids)
    }

    private const val AUTO_FOR_MS = 3 * 86_400_000L

    private fun autoKept(ctx: Context, provider: Provider, tier: Tier): String? {
        val p = prefs(ctx)
        val fresh = System.currentTimeMillis() - p.getLong("ai_auto_at", 0) < AUTO_FOR_MS
        if (!fresh || p.getString("ai_auto_provider", null) != provider.name) return null
        return p.getString(if (tier == Tier.Light) "ai_auto_light" else "ai_auto_model", null)?.takeIf { it.isNotEmpty() }
    }

    /** The main model picked last time for [provider], while it's fresh (for the settings). */
    fun autoModel(ctx: Context, provider: Provider): String? = autoKept(ctx, provider, Tier.Main)

    /** The models to try, in order: the picked one only, or (automatic) the tier's then the other's. */
    private suspend fun chain(s: Settings, tier: Tier): List<String> {
        val ctx = appContext
        if (!s.auto || ctx == null) return listOf(s.model)
        val resting = restingModels()
        val keptMain = autoKept(ctx, s.provider, Tier.Main)
        val keptLight = autoKept(ctx, s.provider, Tier.Light)
        val (main, light) = if (keptMain != null && keptLight != null && keptMain !in resting && keptLight !in resting) keptMain to keptLight else {
            val ids = runCatching { modelsKept(s) }.getOrNull()
            if (ids == null) {
                check(s.model.isNotEmpty()) { "${s.provider.title}: no model to use" }
                s.model to s.model
            } else {
                val free = ids.filter { it !in resting }
                val m = choose(s.provider, free) ?: s.model
                val l = chooseLight(s.provider, free) ?: m
                if (resting.isEmpty()) prefs(ctx).edit().putString("ai_auto_model", m).putString("ai_auto_light", l).putString("ai_auto_provider", s.provider.name).putLong("ai_auto_at", System.currentTimeMillis()).apply()
                m to l
            }
        }
        val out = (if (tier == Tier.Light) listOf(light, main) else listOf(main, light)).filter { it.isNotEmpty() }.distinct()
        check(out.isNotEmpty()) { "${s.provider.title}: no model to use" }
        return out
    }

    // ---------------------------------------------------------------- limits

    /** Models left alone until then: busy, out of their free limit, or gone. */
    private val resting = java.util.concurrent.ConcurrentHashMap<String, Long>()

    private fun restingModels(): Set<String> {
        val now = System.currentTimeMillis()
        resting.entries.removeIf { it.value < now }
        return resting.keys.toSet()
    }

    /** The circuit breaker: every background question stops until then (ms). */
    @Volatile private var breakerUntil = 0L
    private const val BREAKER_MS = 12 * 60_000L

    /** How long the AI still rests after errors (ms), 0 when it doesn't. */
    fun restingForMs(): Long = (breakerUntil - System.currentTimeMillis()).coerceAtLeast(0)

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

    /** The provider's answer says the model is busy for now (overloaded, high demand), not gone. */
    fun modelBusy(code: Int, why: String): Boolean {
        val w = why.lowercase()
        return code == 503 || code == 529 || listOf("high demand", "overloaded", "unavailable", "try again later").any { it in w }
    }

    /** The model's name in an error says it's gone (retired, renamed, not on this tier). */
    fun modelGone(code: Int, why: String): Boolean {
        val w = why.lowercase()
        return code == 404 || ("model" in w && listOf("not found", "does not exist", "decommission", "deprecated", "no longer", "not supported", "unknown", "invalid").any { it in w })
    }

    /** A 400 about one of the extras (thinking, length, JSON mode). */
    fun refusesExtras(why: String): Boolean {
        val w = why.lowercase()
        return listOf("reasoning", "response_format", "max_tokens", "json_object", "unknown name", "unrecognized", "not supported", "unsupported").any { it in w }
    }

    private class Gone(message: String) : Exception(message)
    private class Busy(message: String) : Exception(message)
    private class Limited(message: String) : Exception(message)

    /** One question every 20 seconds at most (the test, asked by hand, doesn't wait), 150 a day. */
    private const val GAP_MS = 20_000L
    private const val A_DAY = 150
    private var last = 0L
    private var day = 0L
    private var used = 0

    /** How the last question went, for the settings. */
    @Volatile var status = ""
        private set

    /** Providers that refused the extras: asked without them. */
    private val extrasOff = java.util.Collections.synchronizedSet(HashSet<Provider>())

    // ---------------------------------------------------------------- asking

    /** One question. A busy or out-of-limit model rests and one other model is asked after a short
     *  wait; if that fails too, the breaker trips (background questions stop for 12 minutes). */
    suspend fun chat(s: Settings, tier: Tier, byHand: Boolean, maxTokens: Int, system: String, user: String): String {
        val left = restingForMs()
        if (!byHand && left > 0) error("${com.rymplayer.tr("AI resting after errors")} (${left / 60_000 + 1} min)")
        val models = chain(s, tier)
        var last: Exception? = null
        var overloaded = 0
        for ((i, model) in models.take(2).withIndex()) {
            if (i > 0) delay(2500)
            val cur = s.copy(model = model)
            val restMs = try {
                val answer = ask(cur, byHand, maxTokens, system, user)
                if (i > 0) status = "$status · ${com.rymplayer.iso(models[0])} ${com.rymplayer.tr("was busy: another model answered")}"
                return answer
            } catch (g: Gone) {
                if (!s.auto) throw IllegalStateException(g.message)
                appContext?.let { prefs(it).edit().remove("ai_auto_at").apply() }
                last = g
                24 * 3600_000L
            } catch (b: Busy) {
                overloaded++
                last = b
                10 * 60_000L
            } catch (l: Limited) {
                overloaded++
                last = l
                limitWaitMs(l.message.orEmpty())
            }
            resting[model] = System.currentTimeMillis() + restMs
            // Picked by hand: the same model once more (it's the only one).
            if (!s.auto) {
                delay(2500)
                return try { ask(cur, byHand, maxTokens, system, user) } catch (e: Exception) {
                    if (!byHand) breakerUntil = System.currentTimeMillis() + BREAKER_MS
                    throw IllegalStateException(e.message)
                }
            }
        }
        if (overloaded >= minOf(models.size, 2) && !byHand) breakerUntil = System.currentTimeMillis() + BREAKER_MS
        throw IllegalStateException(last?.message ?: "${s.provider.title}: no model to use")
    }

    private suspend fun gate(byHand: Boolean) {
        val wait = synchronized(this) {
            val today = System.currentTimeMillis() / 86_400_000
            if (day != today) { day = today; used = 0 }
            check(used < A_DAY) { "today's questions are used up ($A_DAY)" }
            used++
            val now = System.currentTimeMillis()
            val w = if (byHand) 0L else (last + GAP_MS - now).coerceAtLeast(0)
            last = now + w
            w
        }
        if (wait > 0) delay(wait)
    }

    private suspend fun ask(s: Settings, byHand: Boolean, maxTokens: Int, system: String, user: String): String {
        gate(byHand)
        var extras = s.provider !in extrasOff
        while (true) {
            val body = JSONObject()
                .put("model", s.model)
                .put("temperature", 0.2)
                .put("messages", JSONArray().put(JSONObject().put("role", "system").put("content", system)).put(JSONObject().put("role", "user").put("content", user)))
            if (extras) {
                body.put("max_tokens", maxTokens)
                if ("JSON" in system && "{" in system) body.put("response_format", JSONObject().put("type", "json_object"))
                if (s.provider == Provider.Gemini || s.provider == Provider.Groq) body.put("reasoning_effort", "low")
            }
            val req = Request.Builder().url("${s.base}/chat/completions")
                .post(body.toString().toRequestBody("application/json".toMediaType()))
                .apply { s.key?.let { header("Authorization", "Bearer $it") } }
                .apply { if (s.provider == Provider.OpenRouter) header("X-Title", "RyM") }
                .build()
            val started = System.currentTimeMillis()
            val result: String? = withContext(Dispatchers.IO) {
                // A timeout or a lost connection: like a busy model, with the real reason.
                val r = try { http.newCall(req).execute() } catch (e: java.io.IOException) {
                    status = "${s.provider.title}: ${e.javaClass.simpleName}: ${e.message.orEmpty()}"
                    throw Busy(status)
                }
                r.use {
                    val text = r.body?.string().orEmpty()
                    if (!r.isSuccessful) {
                        val why = runCatching { JSONObject(text).getJSONObject("error").getString("message") }.getOrNull() ?: text.take(160)
                        if (extras && r.code == 400 && refusesExtras(why)) return@withContext null
                        status = "${s.provider.title} ${r.code}: $why"
                        if (modelLimited(r.code, why)) throw Limited(status)
                        if (modelBusy(r.code, why)) throw Busy(status)
                        if (modelGone(r.code, why)) throw Gone(status)
                        error(status)
                    }
                    val answer = JSONObject(text).getJSONArray("choices").getJSONObject(0).getJSONObject("message").getString("content")
                    status = "${s.provider.title} · ${com.rymplayer.iso(s.model)} · ${com.rymplayer.fmt("%.1f", (System.currentTimeMillis() - started) / 1000f)} s"
                    answer
                }
            }
            if (result != null) return result
            // One of the extras refused: never sent to this provider again; asked at once without.
            extrasOff += s.provider
            extras = false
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

    /** A short question asked by hand: shows the key and the model work. */
    private const val TASTE_SYSTEM = "You describe a music listener's taste to them from what their player learned. " +
        "Write 3 to 5 short sentences in plain everyday words, speaking to them (you). Say what they like, when they listen to what, " +
        "and what they skip. Use only the facts given; never invent artists or habits. No lists, no headings."

    private const val FIX_SYSTEM = "A music player described a listener's taste, and the listener corrects it. " +
        "From their words, pick the artists they want more of and fewer of, only from the list of known artists, written exactly as listed. " +
        "Answer only JSON: {\"more\": [\"...\"], \"less\": [\"...\"]}. Empty lists when none fit."

    /** "Describe my taste": what RaM points learned, in a few sentences, in the app's language. */
    suspend fun describeTaste(ctx: Context, s: Settings): String {
        val lang = if (com.rymplayer.I18n.arabic) "Write in simple Iraqi Arabic." else "Write in English."
        return chat(s, Tier.Main, true, 350, "$TASTE_SYSTEM $lang", RamPoints.tasteFacts(ctx)).trim()
    }

    /** The artists for more and fewer suggestions in [answer] (see FIX_SYSTEM). */
    fun parseTasteFix(answer: String): Pair<List<String>, List<String>> {
        val v = jsonIn(answer) as? JSONObject ?: return emptyList<String>() to emptyList()
        fun list(k: String) = v.optJSONArray(k)?.let { a -> (0 until a.length()).mapNotNull { a.opt(it) as? String }.take(20) }.orEmpty()
        return list("more") to list("less")
    }

    /** "Correct it": the user's words turned into more or fewer of known artists (one question); what changed, in a line. */
    suspend fun fixTaste(ctx: Context, s: Settings, words: String): String {
        val answer = chat(s, Tier.Light, true, 200, FIX_SYSTEM, "${RamPoints.tasteFacts(ctx)}\n\nThe listener says: $words")
        val (more, less) = parseTasteFix(answer).let { (m, l) -> RamPoints.applyTasteFix(ctx, m, l) }
        if (more.isEmpty() && less.isEmpty()) return com.rymplayer.tr("No known artist in that: try their names")
        return listOf(com.rymplayer.tr("More of") to more, com.rymplayer.tr("Less of") to less).filter { it.second.isNotEmpty() }
            .joinToString(" · ") { (w, v) -> "$w: ${v.joinToString(", ")}" }
    }

    suspend fun test(s: Settings): String = chat(s, Tier.Light, true, 20, "You answer in one short line.", "Say: RyM is connected.").lineSequence().firstOrNull().orEmpty().take(80)

    // ---------------------------------------------------------------- kinds

    private const val KINDS_SYSTEM = "Classify each music artist by audio kind. Codes: S=songs/music (any genre or language), " +
        "H=Husseini (Shia latmiyat, radood, Muharram/Ashura poems), Q=Quran recitation, N=Islamic nasheed (not Husseini), " +
        "T=talk (podcast, lecture, sermon). Lines are \"n: artist | sample titles\". Reply in plain text only, one line " +
        "per artist as number:code, e.g.\n1:H\n2:S\n? if unsure. No JSON, quotes or explanations."

    /** A kind from its one-letter code (or its word, for a model that writes it out). */
    fun kindOfCode(w: String): RamPoints.Kind? = when (w.trim().lowercase()) {
        "s", "songs", "song", "music" -> RamPoints.Kind.Songs
        "h", "husseini", "hussaini", "husaini", "latmiya", "latmiyat" -> RamPoints.Kind.Husseini
        "q", "quran", "qur'an", "koran" -> RamPoints.Kind.Quran
        "n", "nasheed", "nasheeds" -> RamPoints.Kind.Nasheed
        "t", "talk", "talks", "podcast" -> RamPoints.Kind.Talk
        else -> null
    }

    /** The question's lines: "1: artist | title; title" (no links, pictures or lengths). */
    fun kindsLines(artists: List<Pair<String, List<String>>>): String = artists.withIndex().joinToString("\n") { (i, a) ->
        val titles = a.second.take(2).map { it.take(60) }
        if (titles.isEmpty()) "${i + 1}: ${a.first}" else "${i + 1}: ${a.first} | ${titles.joinToString("; ")}"
    }

    /** Every `number:word` pair in a text ("1:H", "2: S", "\"3\":\"Q\""), whatever is around them. */
    private val NUMBER_WORD = Regex("""(?<![\p{L}\p{N}])(\d+)["' ]*[:=\-).]["' *]*([\p{L}?']+)""")

    /** The model's kind for each artist (as written in [artists]), from its `1:H` lines; anything
     *  else in the answer is passed over (the same reading as the PC's). */
    fun parseKinds(answer: String, artists: List<Pair<String, List<String>>>): Map<String, RamPoints.Kind> =
        NUMBER_WORD.findAll(answer).mapNotNull { m ->
            val a = artists.getOrNull((m.groupValues[1].toIntOrNull() ?: return@mapNotNull null) - 1) ?: return@mapNotNull null
            val kind = kindOfCode(m.groupValues[2]) ?: return@mapNotNull null
            a.first to kind
        }.toMap()

    /** Artists waiting to be asked about, and since when (ms) the oldest waits. */
    private val pending = mutableListOf<Pair<String, List<String>>>()
    private var pendingSince = 0L
    private val kindsRunning = AtomicBoolean(false)

    /** The artists of [tracks] nothing local can tell join the queue; it goes as one question when
     *  20 wait or the oldest has waited 10 minutes. The answers are kept for good. */
    suspend fun learnKinds(ctx: Context, tracks: List<Track>) {
        if (!wants(ctx, "kinds")) return
        val s = settings(ctx) ?: return
        val fresh = withContext(Dispatchers.IO) { RamPoints.unknownForAi(RamPoints.load(ctx), tracks, 60) }
        val batch = synchronized(pending) {
            for (a in fresh) if (pending.none { it.first.equals(a.first, true) } && pending.size < 120) pending += a
            if (pending.isEmpty()) return
            if (pendingSince == 0L) pendingSince = System.currentTimeMillis()
            if (pending.size < 20 && System.currentTimeMillis() - pendingSince < 10 * 60_000L) return
            val b = pending.take(30)
            repeat(b.size) { pending.removeAt(0) }
            pendingSince = if (pending.isEmpty()) 0L else System.currentTimeMillis()
            b
        }
        if (!kindsRunning.compareAndSet(false, true)) {
            synchronized(pending) { pending += batch }
            return
        }
        try {
            val found = runCatching { parseKinds(chat(s, Tier.Light, false, batch.size * 10 + 40, KINDS_SYSTEM, kindsLines(batch)), batch) }.getOrNull()
            if (found != null) withContext(Dispatchers.IO) { RamPoints.learnAiKinds(ctx, batch.map { it.first }, found) }
            else synchronized(pending) { pending += batch; if (pendingSince == 0L) pendingSince = System.currentTimeMillis() }
        } finally {
            kindsRunning.set(false)
        }
    }

    // ---------------------------------------------------------------- up next

    private const val ORDER_SYSTEM = "Order the candidate songs to follow the playing song: same mood and language first, " +
        "smooth flow, never the same artist twice in a row, nothing played lately, leave out songs that don't fit. " +
        "Reply in plain text only: one line of candidate numbers, best first, comma-separated, at most 15, e.g. " +
        "3,1,5,2,4. No JSON or explanations."

    /** How many coming songs one question orders. */
    const val ORDER_BATCH = 15

    private fun line(t: Track) = "${t.title.take(60)} — ${t.artist.split(',', '&', '·').first().trim().take(40)}"

    /** The ids in the model's order, from its line of candidate numbers ("3,1,5"): the line that
     *  holds only numbers (commas, spaces, brackets are fine), else every number in the answer. */
    fun parseOrder(answer: String, candidates: List<Track>): List<String> {
        val only = answer.lines().firstOrNull { l -> l.any(Char::isDigit) && l.all { it.isDigit() || it in " ,;[]().\"" } }
        return Regex("[0-9]+").findAll(only ?: answer).mapNotNull { candidates.getOrNull(it.value.toInt() - 1)?.videoId }.distinct().toList()
    }

    private val orderRunning = AtomicBoolean(false)

    /** The coming songs ([candidates], at most 15) in the model's order. One at a time. */
    suspend fun order(s: Settings, now: Track, recent: List<Track>, candidates: List<Track>): List<String> {
        check(orderRunning.compareAndSet(false, true)) { "already asking" }
        try {
            val batch = candidates.take(ORDER_BATCH)
            val user = "Playing: ${line(now)}\nRecent: ${recent.take(8).joinToString("; ") { line(it) }}\nCandidates:\n" +
                batch.withIndex().joinToString("\n") { (i, t) -> "${i + 1}: ${line(t)}" }
            return parseOrder(chat(s, Tier.Light, false, 80, ORDER_SYSTEM, user), batch)
        } finally {
            orderRunning.set(false)
        }
    }

    // ---------------------------------------------------------------- AI picks

    private const val PICKS_SYSTEM = "Suggest 12 real songs this listener would love but hasn't played: some lesser-known songs " +
        "by artists they like, most by close artists. Keep their language mix and the kinds they hear (Husseini or Quran too, " +
        "in their share). Reply JSON only: [[\"title\",\"artist\"],...]."

    /** (title, artist) pairs: `[["t","a"]]`, or `{"songs":[{"title","artist"}]}`. */
    fun parsePicks(answer: String): List<Pair<String, String>> {
        val list = when (val j = jsonIn(answer)) {
            is JSONObject -> j.optJSONArray("songs") ?: j.keys().asSequence().mapNotNull { j.optJSONArray(it) }.firstOrNull()
            is JSONArray -> j
            else -> null
        } ?: return emptyList()
        return (0 until list.length()).mapNotNull { i ->
            val (title, artist) = when (val v = list.opt(i)) {
                is JSONArray -> (v.optString(0).trim()) to (v.optString(1).trim())
                is JSONObject -> v.optString("title").trim() to v.optString("artist").trim()
                else -> return@mapNotNull null
            }
            (title to artist).takeIf { title.isNotEmpty() && artist.isNotEmpty() && title.length < 200 && artist.length < 120 }
        }.take(16)
    }

    private const val PICKS_FOR_MS = 24 * 3600 * 1000L
    private val picksRunning = AtomicBoolean(false)

    /** The "AI picks" shelf, shown at once from what's kept; a day old (or missing), it's asked
     *  again in the background (the home page is opening) and shows the next time. */
    suspend fun picks(ctx: Context, api: MusicApi): List<Track> {
        if (!wants(ctx, "picks")) return emptyList()
        val s = settings(ctx) ?: return emptyList()
        val kept = PageCache.loadTracks(ctx, "ai_picks")
        val stale = kept.isEmpty() || System.currentTimeMillis() - prefs(ctx).getLong("ai_picks_at", 0) >= PICKS_FOR_MS
        if (stale && restingForMs() == 0L && picksRunning.compareAndSet(false, true)) {
            val app = ctx.applicationContext
            scope.launch {
                try { refreshPicks(app, s, api) } finally { picksRunning.set(false) }
            }
        }
        return kept
    }

    private suspend fun refreshPicks(ctx: Context, s: Settings, api: MusicApi) {
        val recent = Recent.tracks(ctx)
        val favourites = Recent.favourites(ctx, 20)
        val user = "Likes: ${favourites.joinToString("; ") { line(it) }}\nRecent: ${recent.take(15).joinToString("; ") { line(it) }}"
        val wanted = runCatching { parsePicks(chat(s, Tier.Main, false, 600, PICKS_SYSTEM, user)) }.getOrNull() ?: return
        val played = (recent + favourites).map { it.videoId }.toSet()
        // Each found on YouTube Music (no AI), a few at a time.
        val found = coroutineScope {
            wanted.chunked(4).flatMap { chunk ->
                chunk.map { (title, artist) ->
                    async { runCatching { api.search("$title $artist").firstOrNull { it.link == null && isYouTube(it.videoId) } }.getOrNull() }
                }.awaitAll().filterNotNull()
            }
        }.filter { it.videoId !in played }.distinctBy { it.videoId }
        if (found.isNotEmpty()) {
            PageCache.saveTracks(ctx, "ai_picks", found)
            prefs(ctx).edit().putLong("ai_picks_at", System.currentTimeMillis()).apply()
        }
    }

    /** Forgets the kept picks (the next home page asks again). */
    fun forgetPicks(ctx: Context) = prefs(ctx).edit().remove("ai_picks_at").apply()
}
