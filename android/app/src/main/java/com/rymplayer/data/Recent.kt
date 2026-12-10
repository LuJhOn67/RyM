package com.rymplayer.data

import android.content.Context

/**
 * Songs played on this phone, newest first, with how often each was played: the home page's
 * "Recently played" row, and the seeds and favourites its mix is made from.
 */
object Recent {
    private const val KEEP = 300

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("recent", Context.MODE_PRIVATE)

    /** The songs, newest first. */
    fun tracks(ctx: Context): List<Track> = PageCache.loadTracks(ctx, "recent")

    /** A song started playing: it goes to the front, its count goes up. */
    fun played(ctx: Context, t: Track) {
        if (t.link != null || t.videoId.isEmpty()) return
        val list = tracks(ctx).filter { it.videoId != t.videoId }.toMutableList()
        list.add(0, t.copy(album = ""))
        val kept = list.take(KEEP)
        PageCache.saveTracks(ctx, "recent", kept)
        val p = prefs(ctx)
        val edit = p.edit().putInt("n:${t.videoId}", p.getInt("n:${t.videoId}", 0) + 1).putLong("t:${t.videoId}", System.currentTimeMillis())
        // Counts of songs that fell off the list go too.
        for (gone in list.drop(KEEP)) edit.remove("n:${gone.videoId}").remove("t:${gone.videoId}")
        edit.apply()
    }

    /** When the song last played here (ms since 1970; 0: never). */
    fun playedAt(ctx: Context, videoId: String): Long = prefs(ctx).getLong("t:$videoId", 0L)

    /** The most played songs (played more than once; ties: the more recent first). */
    fun favourites(ctx: Context, n: Int): List<Track> {
        val p = prefs(ctx)
        return tracks(ctx).filter { p.getInt("n:${it.videoId}", 0) > 1 }
            .sortedWith(compareByDescending<Track> { p.getInt("n:${it.videoId}", 0) }.thenByDescending { p.getLong("t:${it.videoId}", 0L) })
            .take(n)
    }

    // ------------------------------------------------------------ listening stats

    /** Time listened since the last write: artist -> ms (written once a minute, not every second). */
    private val pending = HashMap<String, Long>()

    private fun stats(ctx: Context) = ctx.getSharedPreferences("stats", Context.MODE_PRIVATE)

    fun month(now: Long = System.currentTimeMillis()): String =
        java.text.SimpleDateFormat("yyyy-MM", java.util.Locale.US).apply { timeZone = java.util.TimeZone.getTimeZone("UTC") }.format(java.util.Date(now))

    @Synchronized
    fun listened(t: Track, ms: Long) {
        if (ms <= 0 || ms > 6 * 60 * 60 * 1000L) return
        val artist = t.artist.split(',', '&').first().trim()
        pending[artist] = (pending[artist] ?: 0L) + ms
    }

    @Synchronized
    fun flushListening(ctx: Context) {
        if (pending.isEmpty()) return
        val p = stats(ctx)
        val m = month()
        val edit = p.edit()
        var total = p.getLong("total", 0L)
        var monthMs = p.getLong("m:$m", 0L)
        for ((artist, ms) in pending) {
            total += ms
            monthMs += ms
            if (artist.isNotEmpty()) edit.putLong("a:$m:$artist", p.getLong("a:$m:$artist", 0L) + ms)
        }
        // Each day's time too (the week's bars), the last 14 days kept.
        val d = day()
        edit.putLong("d:$d", p.getLong("d:$d", 0L) + pending.values.sum())
        val oldest = day(System.currentTimeMillis() - 14 * 86_400_000L)
        for (k in p.all.keys) if (k.startsWith("d:") && k.removePrefix("d:") < oldest) edit.remove(k)
        edit.putLong("total", total).putLong("m:$m", monthMs).apply()
        pending.clear()
    }

    /** A day as yyyy-MM-dd, in the phone's time zone (where its midnight is). */
    fun day(at: Long = System.currentTimeMillis()): String =
        java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US).format(java.util.Date(at))

    /** The last 7 days' listening, oldest first (day, ms), and every play counted so far. */
    data class Week(val days: List<Pair<String, Long>>, val plays: Int)

    fun week(ctx: Context): Week {
        flushListening(ctx)
        val p = stats(ctx)
        val now = System.currentTimeMillis()
        val days = (6 downTo 0).map { back -> day(now - back * 86_400_000L).let { it to p.getLong("d:$it", 0L) } }
        val plays = prefs(ctx).all.entries.sumOf { (k, v) -> if (k.startsWith("n:")) (v as? Int) ?: 0 else 0 }
        return Week(days, plays)
    }

    /** RyM Wrapped: this year's hours, its artists (most first, with hours) and its busiest month. */
    data class Year(val year: String, val hours: Float, val topArtists: List<Pair<String, Float>>, val busiestMonth: Pair<String, Float>?)

    fun wrapped(ctx: Context): Year {
        flushListening(ctx)
        val year = month().take(4)
        val all = stats(ctx).all
        val months = all.filterKeys { it.startsWith("m:$year-") }.mapValues { (it.value as? Long) ?: 0L }
        val artists = HashMap<String, Long>()
        for ((k, v) in all) {
            if (!k.startsWith("a:$year-")) continue
            val name = k.removePrefix("a:").substringAfter(':')
            if (name.isNotEmpty()) artists[name] = (artists[name] ?: 0L) + ((v as? Long) ?: 0L)
        }
        val hours = { ms: Long -> ms / 3_600_000f }
        return Year(
            year,
            hours(months.values.sum()),
            artists.entries.sortedByDescending { it.value }.take(10).map { it.key to hours(it.value) },
            months.maxByOrNull { it.value }?.takeIf { it.value > 0 }?.let { it.key.removePrefix("m:") to hours(it.value) },
        )
    }

    /** A month in numbers, for the recap shown once when the next month starts (as the PC's stats::MonthRecap). */
    data class MonthRecap(val month: String, val hours: Float, val topArtists: List<Pair<String, Float>>)

    /** "2026-11" -> "2026-10"; January goes back to December of the year before. */
    fun prevMonth(m: String): String {
        val y = m.substringBefore('-').toIntOrNull() ?: 1970
        val mo = m.substringAfter('-').toIntOrNull() ?: 1
        return if (mo <= 1) "${y - 1}-12" else "%d-%02d".format(java.util.Locale.US, y, mo - 1)
    }

    /** Last month's recap; null when nothing was played then (a minute at least). */
    fun lastMonth(ctx: Context): MonthRecap? {
        flushListening(ctx)
        val key = prevMonth(month())
        val p = stats(ctx)
        val ms = p.getLong("m:$key", 0L)
        if (ms < 60_000) return null
        val prefix = "a:$key:"
        val artists = p.all.filterKeys { it.startsWith(prefix) }.map { (k, v) -> k.removePrefix(prefix) to ((v as? Long ?: 0L) / 3_600_000f) }.sortedByDescending { it.second }.take(5)
        return MonthRecap(key, ms / 3_600_000f, artists)
    }

    /** "Your recap": hours this month and in all, the most played songs (with plays), the top artists this month (with hours). */
    data class Recap(val hoursMonth: Float, val hoursTotal: Float, val topSongs: List<Pair<Track, Int>>, val topArtists: List<Pair<String, Float>>)

    fun recap(ctx: Context): Recap {
        flushListening(ctx)
        val p = stats(ctx)
        val m = month()
        val counts = prefs(ctx)
        val songs = tracks(ctx).map { it to counts.getInt("n:${it.videoId}", 0) }.filter { it.second > 0 }.sortedByDescending { it.second }.take(10)
        val prefix = "a:$m:"
        val artists = p.all.filterKeys { it.startsWith(prefix) }.map { (k, v) -> k.removePrefix(prefix) to ((v as? Long ?: 0L) / 3_600_000f) }.sortedByDescending { it.second }.take(10)
        return Recap(p.getLong("m:$m", 0L) / 3_600_000f, p.getLong("total", 0L) / 3_600_000f, songs, artists)
    }
}
