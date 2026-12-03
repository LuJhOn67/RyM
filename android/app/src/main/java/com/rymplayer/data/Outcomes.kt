package com.rymplayer.data

import android.content.Context
import org.json.JSONObject
import java.io.File
import java.util.Calendar

/**
 * RaM points' memory of how songs ended (the PC's outcomes.rs): each end with its artist, whether
 * it was heard through, and the hour and weekday. From it Up next learns which artists suit this
 * kind of day and this time of day, gives new songs a fair chance by how their artist's songs
 * did, and keeps artists skipped this session off for now. Nothing leaves the phone.
 */
object Outcomes {
    /** What the ends taught, for one Up next: by artist, heard / all on weekend days and other days, and in each part of the day. */
    class Learned(
        val days: Map<String, IntArray> = emptyMap(),
        val hours: Map<String, IntArray> = emptyMap(),
        val sessionSkips: Map<String, Int> = emptyMap(),
        val hour: Int = 12,
        val weekday: Int = 1,
    )

    private const val KEPT = 20_000
    private const val SESSION_GAP = 45L * 60 * 1000

    private fun file(ctx: Context) = File(ctx.filesDir, "outcomes.jsonl")

    private val sessionSkips = HashMap<String, Int>()
    private var sessionLast = 0L
    private var written = 0
    /** The log read once, then each end added as it comes (reading it again took the screen's thread). */
    private var cache: Pair<HashMap<String, IntArray>, HashMap<String, IntArray>>? = null

    /** Heard enough to count as a good suggestion (the PC's is_good). */
    fun isGood(listened: Float, length: Float) = !RamPoints.isSkip(listened, length) && (listened >= 90f || (length > 0f && listened >= length * 0.5f))

    /** The local hour and weekday (0 Sunday). */
    fun hourWeekday(now: Long): Pair<Int, Int> {
        val c = Calendar.getInstance().apply { timeInMillis = now }
        return c.get(Calendar.HOUR_OF_DAY) to c.get(Calendar.DAY_OF_WEEK) - 1
    }

    /** A song ended after [listened] of [length] seconds: written down. */
    @Synchronized
    fun record(ctx: Context, t: Track, listened: Float, length: Float, now: Long = System.currentTimeMillis()) {
        if (t.videoId.isEmpty() || length <= 0f) return
        val artist = RamPoints.firstArtist(t.artist)
        if (now - sessionLast > SESSION_GAP) sessionSkips.clear()
        sessionLast = now
        if (RamPoints.isSkip(listened, length)) sessionSkips[artist] = (sessionSkips[artist] ?: 0) + 1
        val (hour, weekday) = hourWeekday(now)
        val good = isGood(listened, length)
        val line = JSONObject().put("at", now / 1000).put("id", t.videoId).put("artist", artist).put("good", good).put("hour", hour).put("weekday", weekday)
        runCatching { file(ctx).appendText("$line\n") }
        // Counting the whole log every song is waste: once at start, then every 500 ends.
        if (written++ % 500 == 0) trim(ctx)
        cache?.let { (days, hours) -> add(days, hours, artist, good, hour, weekday) }
    }

    private fun trim(ctx: Context) {
        val f = file(ctx)
        val lines = runCatching { f.readLines() }.getOrNull() ?: return
        if (lines.size <= KEPT + KEPT / 4) return
        val tmp = File(f.parentFile, f.name + ".tmp")
        runCatching {
            tmp.writeText(lines.takeLast(KEPT).joinToString("\n", postfix = "\n"))
            tmp.renameTo(f)
        }
    }

    /**
     * What the ends taught, now. The log is read the first time only ([RamPoints.movedOn] does it,
     * off the screen's thread); the maps are copies, as [record] adds to the kept ones.
     */
    @Synchronized
    fun learned(ctx: Context, now: Long = System.currentTimeMillis()): Learned {
        val (days, hours) = cache ?: kindsOf(runCatching { file(ctx).readLines() }.getOrDefault(emptyList())).also { cache = it }
        val (hour, weekday) = hourWeekday(now)
        val skips = if (now - sessionLast <= SESSION_GAP) HashMap(sessionSkips) else emptyMap()
        return Learned(days.mapValues { it.value.clone() }, hours.mapValues { it.value.clone() }, skips, hour, weekday)
    }

    /** By artist from the log's lines: heard / all on [weekend, other days], and in each part of the day. */
    fun kindsOf(lines: List<String>): Pair<HashMap<String, IntArray>, HashMap<String, IntArray>> {
        val days = HashMap<String, IntArray>()
        val hours = HashMap<String, IntArray>()
        for (line in lines) {
            val o = runCatching { JSONObject(line) }.getOrNull() ?: continue
            add(days, hours, o.optString("artist"), o.optBoolean("good"), o.optInt("hour"), o.optInt("weekday"))
        }
        return days to hours
    }

    private fun add(days: HashMap<String, IntArray>, hours: HashMap<String, IntArray>, artist: String, good: Boolean, hour: Int, weekday: Int) {
        val d = days.getOrPut(artist) { IntArray(4) }
        val at = if (weekend(weekday)) 0 else 2
        d[at + 1]++
        if (good) d[at]++
        val h = hours.getOrPut(artist) { IntArray(8) }
        val p = partOfDay(hour) * 2
        h[p + 1]++
        if (good) h[p]++
    }

    /** The weekend in Iraq and much of the Arab world: Friday and Saturday. */
    private fun weekend(weekday: Int) = weekday == 5 || weekday == 6

    /** 0 night (0-5), 1 morning, 2 afternoon, 3 evening. */
    fun partOfDay(hour: Int) = (hour / 6).coerceIn(0, 3)

    /** +6 when heard clearly more here than elsewhere, -4 when clearly less; 0 until 4 ends on each side. */
    private fun boost(good: Int, all: Int, goodRest: Int, allRest: Int): Int {
        if (all < 4 || allRest < 4) return 0
        val here = good.toFloat() / all
        val rest = goodRest.toFloat() / allRest
        return if (here > rest + 0.2f) 6 else if (here + 0.2f < rest) -4 else 0
    }

    fun dayBoost(l: Learned, artist: String): Int {
        val k = l.days[artist] ?: return 0
        return if (weekend(l.weekday)) boost(k[0], k[1], k[2], k[3]) else boost(k[2], k[3], k[0], k[1])
    }

    fun hourBoost(l: Learned, artist: String): Int {
        val k = l.hours[artist] ?: return 0
        val p = partOfDay(l.hour)
        var goodRest = 0
        var allRest = 0
        for (q in 0..3) if (q != p) { goodRest += k[q * 2]; allRest += k[q * 2 + 1] }
        return boost(k[p * 2], k[p * 2 + 1], goodRest, allRest)
    }

    /** An artist's heard and all ends. */
    fun artistRecord(l: Learned, artist: String): Pair<Int, Int> = l.days[artist]?.let { (it[0] + it[2]) to (it[1] + it[3]) } ?: (0 to 0)

    /** This session: an artist skipped once -8, twice and more -25. */
    fun sessionPenalty(l: Learned, artist: String) = when (l.sessionSkips[artist] ?: 0) { 0 -> 0; 1 -> -8; else -> -25 }

    /** A draw from Beta([a], [b]) for whole numbers (the [a]-th smallest of a + b - 1 uniform draws), both scaled to 30 at most. */
    fun betaDraw(a: Int, b: Int, uniform: () -> Float): Float {
        var x = a.coerceAtLeast(1)
        var y = b.coerceAtLeast(1)
        val k = (x + y) / 60f
        if (k > 1f) { x = (x / k).let { Math.round(it) }.coerceAtLeast(1); y = (y / k).let { Math.round(it) }.coerceAtLeast(1) }
        val u = List(x + y - 1) { uniform() }.sorted()
        return u.getOrElse(x - 1) { 0.5f }
    }
}
