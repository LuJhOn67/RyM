package com.rymplayer.data

import android.content.Context

/**
 * RaM points: how RyM picks the songs it suggests, in Up next and on the home page ("For you"),
 * the same rules as the PC apps' src/ram_points.rs.
 *
 * - **Kinds never mix.** Every song has a kind: songs, Husseini (latmiyat, nawa'i, qasa'id),
 *   Quran, nasheeds or talk (podcasts, lectures). The words in its title and artist tell; an
 *   artist's songs teach RyM the artist's kind (kept on the phone), and a song nothing tells about
 *   takes the kind of the radio it came in. A Husseini song brings only Husseini, a song only songs.
 * - **Points.** Each song that may come gets points: its place in YouTube's radio, the same artist
 *   as the playing song (a lot), artists heard lately or liked, the same writing (Arabic, Latin,
 *   Japanese...), and new songs over ones played or shown lately. The best go first; the same
 *   artist never twice in a row, liked songs only now and then.
 */
object RamPoints {
    enum class Kind(val shelf: String, val title: String) {
        Songs("Songs for you", "Songs"), Husseini("Husseini for you", "Husseini"), Quran("Quran for you", "Quran"),
        Nasheed("Nasheeds for you", "Nasheeds"), Talk("Talks for you", "Talks"),
    }

    val SHELVES = Kind.entries.map { it.shelf }.toSet()

    private val HUSSEINI = listOf(
        "لطمية", "لطميات", "لطم", "نعي", "نعاوي", "عزاء", "رادود", "الرادود", "محرم", "عاشوراء", "كربلاء", "الطف", "الحسين",
        "حسيني", "حسينية", "حسينيات", "ياحسين", "يا حسين", "الزهراء", "يا زهراء", "يازهراء", "يا زينب", "السيدة زينب", "ام البنين",
        "ابا الفضل", "ابو الفضل", "يا عباس", "العباس", "السجاد", "علي الاكبر", "الامام", "الائمة", "اهل البيت", "يا مهدي",
        "صاحب الزمان", "الاربعين", "مشاية", "موكب", "مواكب", "مواليد", "الكربلائي", "latmiya", "latmiyat", "latmya", "latmia",
        "nauha", "nohay", "nohe", "majlis", "muharram", "ashura", "karbala", "karbalaei", "karbalai", "matam", "radood",
        "ya hussain", "ya hussein", "ya husayn", "imam hussain", "imam hussein", "ya abbas", "ya zahra", "مقتل", "قصيدة حسينية", "قصائد حسينية",
    )
    private val QURAN = listOf("قرآن", "القرآن", "سورة", "تلاوة", "ترتيل", "مرتل", "مجود", "quran", "surah", "surat", "tilawat", "tilawah", "recitation")
    private val NASHEED = listOf("نشيد", "اناشيد", "انشودة", "منشد", "المنشد", "nasheed", "nasheeds", "anasheed", "munshid")
    private val TALK = listOf("بودكاست", "محاضرة", "خطبة", "podcast", "lecture", "sermon", "khutbah", "episode", "ted talk", "talk show")
    /** Words that lean to Quran ("the sheikh", "the reciter") but also come with lectures and
     *  nasheeds: they count only when no other word tells (the same as the PC's). */
    private val QURAN_WEAK = listOf("الشيخ", "القارئ", "قارئ", "sheikh", "shaykh", "qari")
    /** Arabic word beginnings ("and", "the", "with the"...) a word may carry. */
    private val PREFIXES = listOf("وال", "بال", "فال", "لل", "ال", "و", "ب", "ف")

    /** Letters only, lower case; Arabic without its vowel marks and with one form of alif, taa marbuta and yaa. */
    fun normalize(s: String): String {
        val out = StringBuilder(s.length)
        for (c in s) {
            when {
                c in 'ً'..'ٟ' || c == 'ٰ' || c == 'ـ' -> {}
                c == 'أ' || c == 'إ' || c == 'آ' || c == 'ٱ' -> out.append('ا')
                c == 'ة' -> out.append('ه')
                c == 'ى' -> out.append('ي')
                c.isLetterOrDigit() -> out.append(c.lowercaseChar())
                else -> out.append(' ')
            }
        }
        return out.toString()
    }

    private class Words(val kind: Kind, val single: Set<String>, val phrases: List<String>)

    private val telling: List<Words> by lazy {
        // Quran first: a reciter's "imam" shouldn't make it Husseini.
        listOf(Kind.Quran to QURAN, Kind.Husseini to HUSSEINI, Kind.Nasheed to NASHEED, Kind.Talk to TALK).map { (kind, list) ->
            val single = mutableSetOf<String>()
            val phrases = mutableListOf<String>()
            for (w in list) {
                val n = normalize(w).split(' ').filter { it.isNotEmpty() }.joinToString(" ")
                if (' ' in n) phrases += " $n " else single += n
            }
            Words(kind, single, phrases)
        }
    }

    /** The kind the song's own words tell (title, artist, album), if any. */
    fun wordKind(t: Track): Kind? {
        val words = normalize("${t.title} ${t.artist} ${t.album}").split(' ').filter { it.isNotEmpty() }
        val spaced = " ${words.joinToString(" ")} "
        return telling.firstOrNull { w ->
            words.any { word -> word in w.single || PREFIXES.any { p -> word.startsWith(p) && word.removePrefix(p) in w.single } } ||
                w.phrases.any { it in spaced }
        }?.kind ?: Kind.Quran.takeIf { words.any { word -> weakQuran.contains(word) } }
    }

    private val weakQuran by lazy { QURAN_WEAK.map { normalize(it).trim() }.toSet() }

    enum class Script { Arabic, Latin, Japanese, Korean, Chinese, Cyrillic, Other }

    /** The writing of the title (the artist's name only when the title has no letters). */
    fun script(t: Track): Script = scriptOf(t.title).takeIf { it != Script.Other } ?: scriptOf(t.artist)

    private fun scriptOf(text: String): Script {
        val n = IntArray(6)
        for (c in text) {
            when (c.code) {
                in 0x0600..0x06FF, in 0x0750..0x077F, in 0x08A0..0x08FF, in 0xFB50..0xFDFF, in 0xFE70..0xFEFF -> n[0]++
                in 0x41..0x5A, in 0x61..0x7A, in 0xC0..0x24F -> n[1]++
                in 0x3040..0x30FF -> n[2]++
                in 0xAC00..0xD7AF, in 0x1100..0x11FF -> n[3]++
                in 0x4E00..0x9FFF -> n[4]++
                in 0x0400..0x04FF -> n[5]++
            }
        }
        if (n[2] > 0) return Script.Japanese
        val best = n.indices.maxBy { n[it] }
        if (n[best] == 0) return Script.Other
        return listOf(Script.Arabic, Script.Latin, Script.Japanese, Script.Korean, Script.Chinese, Script.Cyrillic)[best]
    }

    fun firstArtist(artist: String): String = Radio.firstArtist(artist)

    /**
     * Points for how much of a song was heard (the same as the PC's heard_points): skipped in
     * its first 30 seconds, SKIP; left before 30%, up to EARLY_LEAVE (the earlier the more); from
     * 30% to 80%, from 0 up to FINISH; 80% or more, FINISH.
     */
    /**
     * The favorites by RaM points, for the recap: the songs with the most points now (named from
     * [known], songs played here) and the artists. The same as the PC's ram_points::favorites.
     */
    fun favorites(ctx: Context, known: List<Track>, n: Int): Pair<List<Pair<Track, Float>>, List<Pair<String, Float>>> {
        val notes = load(ctx)
        val now = System.currentTimeMillis()
        val byId = known.associateBy { it.videoId }
        val songs = notes.tracks.keys.mapNotNull { id -> byId[id]?.let { it to notes.trackPoints(id, now) } }
            .filter { it.second > 0f }.sortedByDescending { it.second }.take(n)
        val artists = notes.affinity.map { (a, p) -> (notes.names[a] ?: a) to p + (notes.bias[a] ?: 0) }
            .filter { it.second > 0f }.sortedByDescending { it.second }.take(n)
        return songs to artists
    }

    /**
     * Song points for the other device (RaM points sync over the Wi-Fi): a line a song with its
     * id, points, last play and the week's start (seconds since 1970) and plays this week. The
     * same as the PC's ram_points::export_scores.
     */
    @Synchronized
    fun exportScores(ctx: Context): String = load(ctx).export()

    /** The other device's song points: for each song, the device that played it last wins. */
    @Synchronized
    fun mergeScores(ctx: Context, text: String, restore: Boolean = false): Int {
        val notes = load(ctx)
        val changed = notes.mergeScores(text, restore)
        if (changed > 0) save(ctx, notes)
        return changed
    }

    /** Up next from familiar songs (0) to new ones (4), 2 balanced, 5 automatic (the setting, set by the app). */
    @Volatile var discovery = 5

    val DISCOVERY_NAMES = listOf("Familiar", "Mostly familiar", "Balanced", "Mostly new", "New", "Automatic")

    /**
     * "Automatic" (the PC's auto_discovery): new songs heard about as often as known ones (less 15%)
     * stay balanced; heard more, more new ones; skipped more, more familiar. Balanced until 8 of each ended.
     */
    fun autoDiscovery(tried: FloatArray): Int {
        val (newHeard, newAll, knownHeard, knownAll) = tried
        if (newAll < 8f || knownAll < 8f) return 2
        val gap = newHeard / newAll - knownHeard / knownAll
        return Math.round(2f + (gap + 0.15f) * 6f).coerceIn(0, 4)
    }

    /** The level used now: the setting, or what Automatic worked out. */
    fun discoveryLevel(tried: FloatArray): Int = if (discovery == 5) autoDiscovery(tried) else discovery

    /** What "Automatic" was on when the points were last read (the settings draw it often). */
    @Volatile private var autoNow = 2

    /** "Familiar or new" as the settings show it ("Automatic (Mostly new)"). */
    fun discoveryLabel(level: Int): String =
        if (level >= 5) "${com.rymplayer.tr("Automatic")} (${com.rymplayer.tr(DISCOVERY_NAMES[autoNow])})" else com.rymplayer.tr(DISCOVERY_NAMES[level.coerceIn(0, 4)])

    /** Points for familiar or new, by the [level]: a song never heard gains toward "new", a liked one toward "familiar". */
    fun discoveryPoints(level: Int, heardBefore: Boolean, likedPoints: Float): Int {
        val lean = level - 2
        return when {
            !heardBefore -> lean * 8
            likedPoints > 5f -> -lean * 6
            else -> 0
        }
    }

    /** A quick skip (in the first 30 seconds, before the song's half). */
    fun isSkip(listened: Float, length: Float) = heardPoints(listened, length) == SKIP

    fun heardPoints(listened: Float, length: Float): Float {
        if (listened < 30f && (length <= 0f || listened < length * 0.5f)) return SKIP
        if (length <= 0f) return 0f
        val f = (listened / length).coerceIn(0f, 1f)
        return when {
            f < 0.3f -> EARLY_LEAVE * (0.3f - f) / 0.3f
            f < 0.8f -> FINISH * (f - 0.3f) / 0.5f
            else -> FINISH
        }
    }

    /** What RyM has learned about artists: how much each kind was seen with them. */
    /** [fixed]: artists the user put in a kind by hand (a song's menu); it wins. */
    /** [bias]: points added to (or taken from) an artist ("Recommend more" / "Don't recommend"); [hidden]: songs never suggested again. */
    /** [tracks]: each song's points and when it last played; [affinity]: each artist's share of their songs' points; [names]: artists as written. */
    class Notes(
        val artists: MutableMap<String, IntArray> = HashMap(),
        val fixed: MutableMap<String, Kind> = HashMap(),
        val bias: MutableMap<String, Int> = HashMap(),
        val hidden: MutableSet<String> = HashSet(),
        val tracks: MutableMap<String, Score> = HashMap(),
        val affinity: MutableMap<String, Float> = HashMap(),
        val names: MutableMap<String, String> = HashMap(),
        /** Songs of each kind played at each hour of the day (local time): what fits this hour. */
        val hours: Array<IntArray> = Array(5) { IntArray(24) },
        /** Artists heard one after the other in the same session ("a|b", in order), and how often. */
        val together: MutableMap<String, Int> = HashMap(),
    ) {
        /** The artist last heard (not skipped) and when (ms), for [together]. */
        var lastHeard: Pair<String, Long>? = null

        /** Artists the AI put in a kind (RyM AI, see [Ai]): below the user's word and the song's
         *  own words, above what radios taught. */
        val ai: MutableMap<String, Kind> = HashMap()

        /** Artists already asked about (the AI couldn't tell for some): not asked again. */
        val aiAsked: MutableSet<String> = HashSet()

        /** When all points were last reset (ms, 0: never): it goes to the other device, which resets too. */
        var resetAt = 0L

        /** Artists skipped right after another one in the same session ("a>b": b skipped after a), and how often. */
        val apart: MutableMap<String, Int> = HashMap()

        /** How suggested songs ended, fading: new ones heard, new ones in all, known ones heard, known ones in all. */
        var tried = FloatArray(4)

        /** The song playing was suggested (its id) and new to you, for [tried]. */
        var fresh: Pair<String, Boolean>? = null

        /** Heard at a very low volume (set for one change, not saved): it counts for less. */
        var quiet = false

        private fun share() = if (quiet) QUIET_SHARE else 1f

        /** How often [b] was skipped right after [a] (less each time they were heard together since). */
        fun apart(a: String, b: String): Int = apart["$a>$b"] ?: 0

        private fun skippedAfter(b: String, now: Long) {
            val (a, at) = lastHeard ?: return
            if (b.isEmpty() || a.isEmpty() || a == b || now - at > SESSION_GAP_MS) return
            apart["$a>$b"] = (apart["$a>$b"] ?: 0) + 1
        }

        /** Two artists' place together: how often they were heard one after the other. */
        fun together(a: String, b: String): Int {
            if (a.isEmpty() || b.isEmpty() || a == b) return 0
            return together[if (a < b) "$a|$b" else "$b|$a"] ?: 0
        }

        private fun heardWith(t: Track, now: Long) {
            val b = firstArtist(t.artist)
            val (a, at) = lastHeard ?: return
            if (b.isEmpty() || a.isEmpty() || a == b || now - at > SESSION_GAP_MS) return
            val key = if (a < b) "$a|$b" else "$b|$a"
            together[key] = (together[key] ?: 0) + 1
            // Heard together: one skip of b after a taken back.
            apart["$a>$b"]?.let { n -> if (n <= 1) apart.remove("$a>$b") else apart["$a>$b"] = n - 1 }
        }

        /** [delta] points to the song, and 30% of it to its artist. */
        private fun give(t: Track, delta: Float) {
            if (t.videoId.isEmpty() || delta == 0f) return
            val s = tracks.getOrPut(t.videoId) { Score() }
            s.points = (s.points + delta).coerceIn(-100f, 100f)
            val artist = firstArtist(t.artist)
            if (artist.isNotEmpty()) {
                names.getOrPut(artist) { t.artist.split(',', '&').first().trim() }
                affinity[artist] = ((affinity[artist] ?: 0f) + delta * TO_ARTIST).coerceIn(-60f, 60f)
            }
        }

        /** The song starts. Picked by hand, its minus points go first (back to 0). */
        fun played(t: Track, manual: Boolean, now: Long) {
            if (t.videoId.isEmpty()) return
            // Played again by hand soon after (and not skipped before): a replay.
            val replay = manual && tracks[t.videoId]?.let { it.points >= 0f && it.last > 0 && now - it.last < REPLAY_WITHIN_MS } == true
            val below = tracks[t.videoId]?.points?.takeIf { it < 0f }
            if (manual && below != null) give(t, -below)
            // Suggested (not picked by hand): new to you or not, for "Familiar or new" on Automatic.
            fresh = if (manual) null else t.videoId to (t.videoId !in tracks)
            give(t, (PLAY + if (replay) REPLAY else 0f) * share())
            val s = tracks.getValue(t.videoId)
            s.last = now
            if (now - s.week >= WEEK_MS) {
                s.week = now
                s.plays = 0
            }
            s.plays++
            // The time of day it was played in.
            val hour = localHour(now)
            s.buckets[bucket(hour)]++
            heardWith(t, now)
            // What kind plays at this hour (local time).
            kindOf(t)?.let { k -> hours[k.ordinal][hour]++ }
        }

        /** The other device's song points (times in seconds): the newer play of each song wins. */
        /** [restore]: a file the user picked: its points come back even from before a reset here (the reset date stays). */
        fun mergeScores(text: String, restore: Boolean = false): Int {
            // Only numbers and names are read (nothing in it is ever run), and checked: a real
            // number in range (not NaN or infinite), a song id of a known shape, a time not far in
            // the future, names without control characters. Anything else is passed over.
            fun points(s: String) = s.trim().toFloatOrNull()?.takeIf { it.isFinite() }?.coerceIn(-100f, 100f)
            fun time(s: String) = s.trim().toLongOrNull()?.takeIf { it >= 0 && it <= System.currentTimeMillis() / 1000 + 86_400 }
            fun songId(s: String) = (s.length == 11 && s.all { it.isLetterOrDigit() && it.code < 128 || it == '-' || it == '_' }) ||
                (s.startsWith("sc.") && s.length > 3 && s.drop(3).all { it.isDigit() }) ||
                ((s.startsWith("local:") || s.startsWith("file:")) && s.length < 1024 && s.none { it.isISOControl() })
            fun name(s: String) = s.filterNot { it.isISOControl() }.take(200).trim().takeIf { it.isNotEmpty() }
            var changed = 0
            // Their last reset, when newer: this phone resets too (songs played here since stay).
            val theirsReset = (text.lineSequence().firstNotNullOfOrNull { it.removePrefix("#reset\t").takeIf { r -> r != it } }?.let(::time) ?: 0L) * 1000
            if (theirsReset > resetAt && !restore) {
                tracks.values.removeAll { it.last < theirsReset }
                affinity.clear(); bias.clear(); names.clear()
                resetAt = theirsReset
                changed++
            }
            // Artists' points come only from a device reset as lately (an older one's are from before the reset).
            val artistsOk = restore || theirsReset >= resetAt
            for (line in text.lineSequence()) {
                val f = line.split('\t')
                // An artist's points: taken when this phone has none for them.
                if (f.firstOrNull() == "#artist") {
                    val a = f.getOrNull(1)?.let(::name)
                    val p = f.getOrNull(2)?.let(::points)
                    if (artistsOk && a != null && p != null && a !in affinity) {
                        affinity[a] = p
                        f.getOrNull(3)?.let(::name)?.let { names[a] = it }
                        changed++
                    }
                    continue
                }
                if (f.size < 3 || !songId(f[0])) continue
                val points = points(f[1]) ?: continue
                val last = (time(f[2]) ?: continue) * 1000
                // Played before the last reset: it stays reset (a file the user picked brings it back).
                if (last < resetAt && !restore) continue
                val mine = tracks[f[0]]
                if (mine != null && mine.last >= last) continue
                // Times of day aren't sent: this phone's own stay.
                tracks[f[0]] = Score(points, last, (f.getOrNull(3)?.trim()?.toIntOrNull() ?: 0).coerceIn(0, 100_000), (f.getOrNull(4)?.let(::time) ?: 0L) * 1000, mine?.buckets ?: IntArray(4))
                changed++
            }
            return changed
        }

        /** A sign the song is loved: its points go up (and 30% to its artist). */
        fun love(t: Track, how: Love) = give(t, how.points)

        /** The song stopped after [listened] of its [length] seconds: a quick skip loses points, hearing it to the end gives some. */
        fun left(t: Track, listened: Float, length: Float, now: Long = System.currentTimeMillis()) {
            val points = heardPoints(listened, length) * share()
            if (points != 0f) give(t, points)
            val f = fresh
            fresh = null
            if (f != null && f.first == t.videoId && !quiet) {
                for (i in tried.indices) tried[i] *= 0.99f
                val at = if (f.second) 0 else 2
                if (Outcomes.isGood(listened, length)) tried[at] += 1f
                tried[at + 1] += 1f
            }
            if (!isSkip(listened, length)) lastHeard = firstArtist(t.artist) to now
            else if (!quiet) skippedAfter(firstArtist(t.artist), now)
        }

        /** The song's points now: 5% less each day since it played, a third for 6 hours after. */
        fun trackPoints(id: String, now: Long): Float {
            val s = tracks[id] ?: return 0f
            val ago = (now - s.last).coerceAtLeast(0L)
            // Minus points fade faster; heard a lot this week, it ranks lower (fatigue).
            val decay = if (s.points < 0f) DECAY_NEGATIVE else DECAY
            var p = s.points * Math.pow(decay.toDouble(), ago.toDouble() / DAY).toFloat()
            if (p > 0f && ago < COOLDOWN_MS) p *= COOLDOWN
            if (p > 0f && s.plays >= FATIGUE_PLAYS && now - s.week < WEEK_MS) p *= FATIGUE
            return p * bucketBoost(s.buckets, bucket(localHour(now)))
        }

        /** This month's [Rewind] (songs named from [known]); its hours are filled in by [RamPoints.rewind]. */
        fun rewind(known: List<Track>, now: Long): Rewind {
            val recent = tracks.filter { it.value.last >= now - 30L * 24 * 60 * 60 * 1000 }
            val byTime = IntArray(4)
            recent.values.forEach { s -> for (i in 0 until 4) byTime[i] += s.buckets[i] }
            val mood = if (byTime.sum() > 0) (0 until 4).maxBy { byTime[it] } else null
            val byId = known.associateBy { it.videoId }
            val lateNight = recent.filter { it.value.buckets[3] > 0 }.mapNotNull { (id, s) -> byId[id]?.let { it to s.buckets[3] } }.maxByOrNull { it.second }?.first
            val topArtist = affinity.map { (a, p) -> a to p + (bias[a] ?: 0) }.filter { it.second > 0f }.maxByOrNull { it.second }?.let { names[it.first] ?: it.first }
            return Rewind(topArtist, lateNight, 0f, mood)
        }

        fun artistPoints(artist: String): Float = affinity[artist] ?: 0f

        /** What songs and artists add to a song's place in a list. */
        fun liking(t: Track, artist: String, now: Long): Int =
            Math.round(trackPoints(t.videoId, now)).coerceIn(-40, 40) + Math.round(artistPoints(artist)).coerceIn(-30, 30)

        fun summary(): Summary {
            val top = affinity.map { (a, n) -> a to n + (bias[a] ?: 0) }.filter { it.second > 0f }.sortedByDescending { it.second }.take(5).map { names[it.first] ?: it.first }
            return Summary(tracks.size, top)
        }

        fun resetAll() {
            tracks.clear(); affinity.clear(); bias.clear(); names.clear(); apart.clear()
            tried = FloatArray(4)
            resetAt = System.currentTimeMillis()
        }

        /** The points as text for the other device or a file (the same as the PC's Notes::export). */
        fun export(): String = buildList {
            add("#reset\t${resetAt / 1000}")
            for ((a, p) in affinity) add("#artist\t${clean(a)}\t$p\t${clean(names[a].orEmpty())}")
            for ((id, s) in tracks) add("${clean(id)}\t${s.points}\t${s.last / 1000}\t${s.plays}\t${s.week / 1000}")
        }.joinToString("\n")

        fun resetNegative() {
            tracks.values.removeAll { it.points < 0f }
            affinity.values.removeAll { it < 0f }
            bias.values.removeAll { it < 0 }
            apart.clear()
        }

        /** See [applyTasteFix]: each artist once (named twice, or in both lists, the first counts). */
        fun fixTaste(more: List<String>, less: List<String>): Pair<List<String>, List<String>> {
            val seen = HashSet<String>()
            fun apply(list: List<String>, step: Int) = list.mapNotNull { n ->
                val key = firstArtist(n)
                names[key]?.takeIf { seen.add(key) }?.also { bias[key] = ((bias[key] ?: 0) + step).coerceIn(-60, 50) }
            }
            return apply(more, 25) to apply(less, -20)
        }

        /** What was learned, as plain lines for the AI ("Describe my taste"; the PC's taste_facts): names, no ids. */
        fun tasteFacts(): String {
            fun name(a: String) = names[a] ?: a
            val artists = affinity.map { (a, n) -> a to n + (bias[a] ?: 0) }.sortedByDescending { it.second }
            val out = mutableListOf(
                "Songs with points: ${tracks.size}",
                "Artists liked most (most first): " + artists.filter { it.second > 3f }.take(15).joinToString(", ") { name(it.first) },
                "Artists often skipped: " + artists.asReversed().filter { it.second < -3f }.take(8).joinToString(", ") { name(it.first) },
            )
            val parts = listOf("Morning", "Afternoon", "Evening", "Late night")
            for ((i, part) in parts.withIndex()) {
                val kinds = Kind.entries.map { k -> k to (0 until 24).filter { bucket(it) == i }.sumOf { hours[k.ordinal][it] } }.filter { it.second > 0 }.sortedByDescending { it.second }
                if (kinds.isNotEmpty()) out += "$part: " + kinds.joinToString(", ") { "${it.first.name} ${it.second}" }
            }
            val (nh, na, kh, ka) = tried
            if (na >= 3f && ka >= 3f) out += "Suggested new songs heard through: ${Math.round(nh / na * 100)}%, known ones: ${Math.round(kh / ka * 100)}%"
            val pairs = apart.filter { it.value >= 2 }.entries.sortedByDescending { it.value }.take(5).mapNotNull { (k, _) -> k.split('>').takeIf { it.size == 2 }?.let { (a, b) -> "${name(a)} then ${name(b)}" } }
            if (pairs.isNotEmpty()) out += "Skipped when one came after the other: " + pairs.joinToString("; ")
            return out.joinToString("\n")
        }

        private fun add(artist: String, kind: Kind, weight: Int) {
            if (artist.isEmpty()) return
            val seen = artists.getOrPut(artist) { IntArray(5) }
            seen[kind.ordinal] += weight
            // Halved now and then, so what's seen lately counts most.
            if (seen.sum() > 120) for (i in seen.indices) seen[i] /= 2
        }

        /** The artist's kind, once it's clear (seen enough, and mostly with one kind). */
        fun artistKind(artist: String): Kind? {
            val seen = artists[artist] ?: return null
            val total = seen.sum()
            val best = seen.indices.maxBy { seen[it] }
            return if (total >= 3 && seen[best] * 10 >= total * 7) Kind.entries[best] else null
        }

        /** The song's kind: its words, else its artist's; null when nothing tells. */
        fun kindOf(t: Track): Kind? = firstArtist(t.artist).let { a -> fixed[a] ?: wordKind(t) ?: ai[a] ?: artistKind(a) }

        /** A radio's song's kind: its own, else the kind known for most of its radio, else songs. */
        fun seedKind(seed: Track, radio: List<Track>): Kind {
            kindOf(seed)?.let { return it }
            val count = IntArray(5)
            for (t in radio) kindOf(t)?.let { count[it.ordinal]++ }
            val best = (1..4).maxBy { count[it] }
            return if (count[best] >= 2 && count[best] * 4 >= radio.size) Kind.entries[best] else Kind.Songs
        }

        /** What a radio teaches: telling words count three for their kind, the others one for the radio's kind. */
        fun learn(kind: Kind, seed: Track, radio: List<Track>) {
            val seedScript = script(seed)
            for (t in listOf(seed) + radio) {
                val artist = firstArtist(t.artist)
                if (artist in fixed) continue
                val k = wordKind(t)
                when {
                    k != null -> add(artist, k, 3)
                    (artistKind(artist) ?: kind) == kind && (kind == Kind.Songs || script(t) == seedScript) -> add(artist, kind, 1)
                }
            }
        }

        fun encode(): String = (artists.entries.sortedByDescending { it.value.sum() }.take(2000)
            .map { (a, c) -> a.replace('\t', ' ').replace('\n', ' ') + "\t" + c.joinToString(",") } +
            fixed.map { (a, k) -> "!" + a.replace('\t', ' ').replace('\n', ' ') + "\t" + k.name }).joinToString("\n")

        companion object {
            fun decode(s: String): Notes = Notes(s.lineSequence().filter { !it.startsWith("!") }.mapNotNull { line ->
                val (a, c) = line.split('\t').takeIf { it.size == 2 } ?: return@mapNotNull null
                val counts = c.split(',').mapNotNull { it.toIntOrNull() }.takeIf { it.size == 5 } ?: return@mapNotNull null
                a to counts.toIntArray()
            }.toMap(HashMap()), s.lineSequence().filter { it.startsWith("!") }.mapNotNull { line ->
                val (a, k) = line.drop(1).split('\t').takeIf { it.size == 2 } ?: return@mapNotNull null
                runCatching { a to Kind.valueOf(k) }.getOrNull()
            }.toMap(HashMap()))
        }
    }

    /** A song's points, when it last played (ms), and its plays this week (since [week] began). */
    /** [buckets]: plays by time of day (see [bucket]): morning, afternoon, evening, late night. */
    class Score(var points: Float = 0f, var last: Long = 0L, var plays: Int = 0, var week: Long = 0L, var buckets: IntArray = IntArray(4))

    /** The times of day songs are played in: morning (06-12), afternoon (12-18), evening (18-24), late night (00-06). */
    val BUCKETS = listOf("Morning", "Afternoon", "Evening", "Late night")

    /** The time of day an hour (0-23, local) falls in (an index into [BUCKETS]). */
    fun bucket(hour: Int): Int = when (Math.floorMod(hour, 24)) {
        in 6..11 -> 0
        in 12..17 -> 1
        in 18..23 -> 2
        else -> 3
    }

    private fun localHour(ms: Long): Int = java.util.Calendar.getInstance().apply { timeInMillis = ms }.get(java.util.Calendar.HOUR_OF_DAY)

    /** A song's boost at time of day [now]: 1 plus up to 30% by its share of plays in it (none before 3 plays). */
    fun bucketBoost(buckets: IntArray, now: Int): Float {
        val total = buckets.sum()
        if (total < 3) return 1f
        return 1f + 0.3f * buckets[Math.floorMod(now, 4)] / total
    }

    /** Smart playlists (the same as the PC's ram_points::Smart): made from RaM points, they change by themselves. */
    enum class Smart(val key: String, val title: String, val about: String) {
        Forgotten("forgotten", "Forgotten favorites", "Songs you love that you haven't played in a month"),
        OnRepeat("repeat", "On repeat", "What you've played most these two weeks"),
        LateNight("late", "Late night", "What you play after midnight"),
    }

    /** A smart playlist's songs (named from [known], songs played here), the first [n]. */
    fun smartList(ctx: Context, key: String, known: List<Track>, n: Int = 100): List<Track> =
        Smart.entries.firstOrNull { it.key == key }?.let { smart(load(ctx), it, known, System.currentTimeMillis(), n) }.orEmpty()

    fun smart(notes: Notes, kind: Smart, known: List<Track>, now: Long, n: Int): List<Track> {
        val byId = known.associateBy { it.videoId }
        val month = 30L * 24 * 60 * 60 * 1000
        return notes.tracks.entries.asSequence()
            .filter { it.key !in notes.hidden }
            .mapNotNull { (id, s) ->
                val t = byId[id] ?: return@mapNotNull null
                val ago = now - s.last
                val rank = when (kind) {
                    Smart.Forgotten -> s.points.takeIf { it > 5f && ago > month }
                    Smart.OnRepeat -> (s.plays + s.points / 1000f).takeIf { ago < month / 2 && s.plays >= 2 }
                    Smart.LateNight -> (s.buckets[3] + s.points / 1000f).takeIf { s.buckets[3] > 0 }
                } ?: return@mapNotNull null
                t to rank
            }
            .sortedByDescending { it.second }.take(n).map { it.first }.toList()
    }

    /** "RyM Rewind", this month in one card (the same as the PC's ram_points::Rewind). */
    data class Rewind(val topArtist: String?, val lateNight: Track?, val hours: Float, val mood: Int?)

    fun rewind(ctx: Context, known: List<Track>): Rewind =
        com.rymplayer.data.Recent.recap(ctx).let { r ->
            // The artist listened to most this month (by hours), like the rest of the card; the
            // points' favorite only before any this month.
            load(ctx).rewind(known, System.currentTimeMillis()).let { it.copy(hours = r.hoursMonth, topArtist = r.topArtists.firstOrNull()?.first ?: it.topArtist) }
        }

    /** What shows a song is loved, beyond playing it (the same as the PC's ram_points::Love). */
    enum class Love(val points: Float) { BackToStart(4f), Download(12f), AddToPlaylist(12f), Like(15f), Unlike(-15f) }

    /** Up next: an artist of your liked songs, more for each liked song of theirs (up to 4); the PC's liked_artist_points. */
    fun likedArtistPoints(likedSongs: Int): Int = if (likedSongs == 0) 0 else 6 + 3 * (likedSongs.coerceAtMost(4) - 1)

    /**
     * Why each song (picked for Up next after [seed]) is there, in a few words ("" when it's
     * plain): in your likes, heard with the seed's artist, a song you like, an artist you play a
     * lot, or new for you. The same as the PC's ram_points::reasons.
     */
    fun reasons(ctx: Context, songs: List<Track>, seed: Track, liked: Set<String>): List<String> {
        val notes = load(ctx)
        val now = System.currentTimeMillis()
        val learned = Outcomes.learned(ctx, now)
        val seedArtist = firstArtist(seed.artist)
        val seedName = seed.artist.split(',', '&').first().trim()
        return songs.map { t ->
            val artist = firstArtist(t.artist)
            when {
                artist.isEmpty() || artist == seedArtist -> ""
                t.videoId in liked -> com.rymplayer.tr("In your likes")
                notes.together(seedArtist, artist) >= 2 -> "${com.rymplayer.tr("Heard with")} $seedName"
                notes.trackPoints(t.videoId, now) >= 15f -> com.rymplayer.tr("A song you like")
                notes.artistPoints(artist) >= 10f -> com.rymplayer.tr("An artist you play a lot")
                Outcomes.hourBoost(learned, artist) > 0 -> com.rymplayer.tr("You play this artist more at this time of day")
                Outcomes.dayBoost(learned, artist) > 0 -> com.rymplayer.tr("You play this artist more on this kind of day")
                t.videoId !in notes.tracks && notes.artistPoints(artist) == 0f -> com.rymplayer.tr("New for you")
                else -> ""
            }
        }
    }

    /** A song was loved ([how]): its points go up, and its artist's. */
    @Synchronized
    fun loved(ctx: Context, t: Track, how: Love) {
        if (t.videoId.isEmpty()) return
        val notes = load(ctx)
        notes.love(t, how)
        save(ctx, notes)
    }

    /** What the settings show: songs with points, and the artists with the most. */
    data class Summary(val tracked: Int, val topArtists: List<String>)

    private const val PLAY = 10f
    private const val FINISH = 6f
    /** Left early (past the first 30 s, before 30% of the song), at most. */
    private const val EARLY_LEAVE = -6f
    private const val SKIP = -15f
    private const val TO_ARTIST = 0.3f
    private const val COOLDOWN = 0.35f
    private const val COOLDOWN_MS = 6L * 60 * 60 * 1000
    private const val DECAY = 0.95f
    private const val DECAY_NEGATIVE = 0.85f
    private const val SESSION_GAP_MS = 45L * 60 * 1000
    private const val REPLAY_WITHIN_MS = 15L * 60 * 1000
    private const val REPLAY = 8f
    private const val FATIGUE_PLAYS = 5
    private const val FATIGUE = 0.6f
    private const val TRACKS_KEPT = 5000

    private fun clean(s: String) = s.replace('\t', ' ').replace('\n', ' ')

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("ram_points", Context.MODE_PRIVATE)

    /** Below this share of the media volume a song is in the background, not really listened to. */
    private const val QUIET_BELOW = 0.15f
    /** What a play, a finish or a skip counts in the background. */
    private const val QUIET_SHARE = 0.3f

    /** The phone's media volume, 0 to 1 (1 when it can't be read). */
    private fun musicVolume(ctx: Context): Float = runCatching {
        val am = ctx.getSystemService(Context.AUDIO_SERVICE) as android.media.AudioManager
        val max = am.getStreamMaxVolume(android.media.AudioManager.STREAM_MUSIC)
        if (max <= 0) 1f else am.getStreamVolume(android.media.AudioManager.STREAM_MUSIC).toFloat() / max
    }.getOrDefault(1f)

    /** What was learned, for "Describe my taste". */
    fun tasteFacts(ctx: Context): String = load(ctx).tasteFacts()

    /** "Correct it": known artists the AI read from the user's words get more (or fewer) suggestions; returns them as written. */
    @Synchronized
    fun applyTasteFix(ctx: Context, more: List<String>, less: List<String>): Pair<List<String>, List<String>> {
        val notes = load(ctx)
        val done = notes.fixTaste(more, less)
        save(ctx, notes)
        return done
    }

    /** "Why this song?" on any song: the biggest thing RaM points knows about it. */
    fun whyText(ctx: Context, t: Track, liked: Set<String>): String =
        reasons(ctx, listOf(t), t.copy(videoId = "", artist = ""), liked).first().ifEmpty { com.rymplayer.tr("RaM points knows nothing about this song yet") }

    /** One song gave way to another: the old one's listening time counts, then the new one is played ([manual]: picked by hand). */
    @Synchronized
    fun movedOn(ctx: Context, left: Triple<Track, Float, Float>?, next: Track, manual: Boolean, now: Long = System.currentTimeMillis()) {
        val notes = load(ctx)
        notes.quiet = musicVolume(ctx) < QUIET_BELOW
        left?.let { (t, listened, length) ->
            notes.left(t, listened, length, now)
            Outcomes.record(ctx, t, listened, length, now)
        }
        // Here, off the screen's thread: the first read of the song-ends log (Up next uses it).
        Outcomes.learned(ctx, now)
        notes.played(next, manual, now)
        save(ctx, notes)
    }

    @Synchronized
    fun summary(ctx: Context): Summary = load(ctx).summary()

    /** "Reset all points": every song's and artist's points back to 0 (kinds and hidden songs stay). */
    @Synchronized
    fun resetAll(ctx: Context) {
        val notes = load(ctx)
        notes.resetAll()
        save(ctx, notes)
    }

    private const val WEEK_MS = 7L * 24 * 60 * 60 * 1000

    /** Why the points reset by themselves now, if they do: the picked day ("date") or a week ("week", only when turned on). */
    fun resetDue(date: String, weekly: Boolean, lastReset: Long, now: Long, today: String): String? = when {
        date.isNotEmpty() && today >= date -> "date"
        weekly && now - lastReset >= WEEK_MS -> "week"
        else -> null
    }

    fun today(): String = java.time.LocalDate.now().toString()

    /** The day the points reset by themselves ("2026-12-31"), or "" for none. */
    fun resetDate(ctx: Context): String = prefs(ctx).getString("reset_date", "").orEmpty()

    fun setResetDate(ctx: Context, date: String) {
        prefs(ctx).edit().putString("reset_date", date).apply()
    }

    /** The weekly reset: off unless the user turns it on (after a warning). */
    fun weeklyReset(ctx: Context): Boolean = prefs(ctx).getBoolean("weekly_reset", false)

    fun setWeeklyReset(ctx: Context, on: Boolean) {
        // The first reset comes a week after turning it on.
        prefs(ctx).edit().putBoolean("weekly_reset", on).putLong("last_reset", System.currentTimeMillis()).apply()
    }

    /** The reset the user scheduled, when it's due: resets and says why ("date" / "week"), else null. */
    @Synchronized
    fun scheduledReset(ctx: Context): String? {
        val p = prefs(ctx)
        val due = resetDue(resetDate(ctx), weeklyReset(ctx), p.getLong("last_reset", 0L), System.currentTimeMillis(), today()) ?: return null
        val notes = load(ctx)
        notes.resetAll()
        save(ctx, notes)
        p.edit().putLong("last_reset", System.currentTimeMillis()).apply()
        if (due == "date") setResetDate(ctx, "")
        return due
    }

    /** "Reset negative points only": skipped songs and artists back to 0; favorites stay. */
    @Synchronized
    fun resetNegative(ctx: Context) {
        val notes = load(ctx)
        notes.resetNegative()
        save(ctx, notes)
    }

    fun load(ctx: Context): Notes {
        val p = prefs(ctx)
        val base = Notes.decode(p.getString("artists", "").orEmpty())
        val bias = p.getString("bias", "").orEmpty().lineSequence().mapNotNull { line ->
            val (a, n) = line.split('\t').takeIf { it.size == 2 } ?: return@mapNotNull null
            n.toIntOrNull()?.let { a to it }
        }.toMap(HashMap())
        val hidden = p.getStringSet("hidden", emptySet()).orEmpty().toHashSet()
        val tracks = p.getString("tracks", "").orEmpty().lineSequence().mapNotNull { line ->
            // id, points, last (and plays, week since 7.4.4.2).
            val parts = line.split('\t').takeIf { it.size >= 3 } ?: return@mapNotNull null
            val points = parts[1].toFloatOrNull() ?: return@mapNotNull null
            parts[0] to Score(points, parts[2].toLongOrNull() ?: 0L, parts.getOrNull(3)?.toIntOrNull() ?: 0, parts.getOrNull(4)?.toLongOrNull() ?: 0L,
                parts.getOrNull(5)?.split(',')?.mapNotNull { it.toIntOrNull() }?.takeIf { it.size == 4 }?.toIntArray() ?: IntArray(4))
        }.toMap(HashMap())
        val affinity = HashMap<String, Float>()
        val names = HashMap<String, String>()
        p.getString("affinity", "").orEmpty().lineSequence().forEach { line ->
            val parts = line.split('\t').takeIf { it.size >= 2 } ?: return@forEach
            val n = parts[1].toFloatOrNull() ?: return@forEach
            affinity[parts[0]] = n
            parts.getOrNull(2)?.takeIf { it.isNotEmpty() }?.let { names[parts[0]] = it }
        }
        // Kind, hour, count lines.
        val hours = Array(5) { IntArray(24) }
        p.getString("hours", "").orEmpty().lineSequence().forEach { line ->
            val (k, h, n) = line.split('\t').takeIf { it.size == 3 }?.map { it.toIntOrNull() ?: -1 } ?: return@forEach
            if (k in 0..4 && h in 0..23 && n > 0) hours[k][h] = n
        }
        val together = HashMap<String, Int>()
        p.getString("together", "").orEmpty().lineSequence().forEach { line ->
            val (k, n) = line.split('\t').takeIf { it.size == 2 } ?: return@forEach
            n.toIntOrNull()?.let { together[k] = it }
        }
        return Notes(rekey(base.artists) { a, b -> IntArray(a.size) { a[it] + b.getOrElse(it) { 0 } } }, rekey(base.fixed) { a, _ -> a }, rekey(bias) { a, b -> a + b }, hidden, tracks, rekey(affinity) { a, b -> a + b }, rekey(names) { a, _ -> a }, hours, together).also { n ->
            p.getString("last_heard", "").orEmpty().split('\t').takeIf { it.size == 2 }?.let { (a, at) -> at.toLongOrNull()?.let { n.lastHeard = a to it } }
            n.resetAt = p.getLong("reset_at", 0L)
            p.getString("ai_kinds", "").orEmpty().lineSequence().forEach { line ->
                val (a, k) = line.split('\t').takeIf { it.size == 2 } ?: return@forEach
                Kind.entries.firstOrNull { it.name == k }?.let { n.ai[a] = it }
            }
            n.aiAsked += p.getStringSet("ai_asked", emptySet()).orEmpty()
            p.getString("apart", "").orEmpty().lineSequence().forEach { line ->
                val (k, c) = line.split('\t').takeIf { it.size == 2 } ?: return@forEach
                c.toIntOrNull()?.let { n.apart[k] = it }
            }
            p.getString("tried", "").orEmpty().split(',').mapNotNull { it.toFloatOrNull() }.takeIf { it.size == 4 }?.let { n.tried = it.toFloatArray() }
            autoNow = autoDiscovery(n.tried)
            p.getString("fresh", "").orEmpty().split('\t').takeIf { it.size == 2 }?.let { (id, new) -> n.fresh = id to (new == "1") }
        }
    }

    /**
     * Artist keys saved before [Radio.normalizeArtistKey] ("adelevevo", "adele - topic") moved
     * onto the normalized key, their counts and points added together, so no earlier points are
     * lost. Songs stay keyed by their id.
     */
    internal fun <V> rekey(map: MutableMap<String, V>, add: (V, V) -> V): MutableMap<String, V> {
        if (map.keys.all { Radio.normalizeArtistKey(it) == it }) return map
        val out = HashMap<String, V>()
        for ((k, v) in map) {
            val key = Radio.normalizeArtistKey(k)
            out[key] = out[key]?.let { add(it, v) } ?: v
        }
        return out
    }

    fun save(ctx: Context, notes: Notes) {
        prefs(ctx).edit()
            .putString("artists", notes.encode())
            .putString("bias", notes.bias.entries.joinToString("\n") { (a, n) -> a.replace('\t', ' ').replace('\n', ' ') + "\t" + n })
            .putStringSet("hidden", notes.hidden.toSet())
            .putString("tracks", notes.tracks.entries.sortedByDescending { kotlin.math.abs(it.value.points) }.take(TRACKS_KEPT)
                .joinToString("\n") { (id, s) -> clean(id) + "\t" + s.points + "\t" + s.last + "\t" + s.plays + "\t" + s.week + "\t" + s.buckets.joinToString(",") })
            .putString("affinity", notes.affinity.entries.joinToString("\n") { (a, n) -> clean(a) + "\t" + n + "\t" + clean(notes.names[a].orEmpty()) })
            .putString("together", notes.together.entries.sortedByDescending { it.value }.take(3000).joinToString("\n") { (k, n) -> clean(k) + "\t" + n })
            .putString("last_heard", notes.lastHeard?.let { clean(it.first) + "\t" + it.second }.orEmpty())
            .putLong("reset_at", notes.resetAt)
            .putString("apart", notes.apart.entries.sortedByDescending { it.value }.take(3000).joinToString("\n") { (k, n) -> clean(k) + "\t" + n })
            .putString("tried", notes.tried.joinToString(","))
            .putString("fresh", notes.fresh?.let { clean(it.first) + "\t" + (if (it.second) "1" else "0") }.orEmpty())
            .putString("ai_kinds", notes.ai.entries.joinToString("\n") { (a, k) -> clean(a) + "\t" + k.name })
            .putStringSet("ai_asked", notes.aiAsked.toSet())
            .putString("hours", (0..4).flatMap { k -> (0..23).filter { notes.hours[k][it] > 0 }.map { h -> "$k\t$h\t${notes.hours[k][h]}" } }.joinToString("\n"))
            .apply()
    }

    /** Artists of [tracks] to ask the AI about (at most [max]): never put in a kind by the user, the
     *  AI or their songs' words, and not asked before; each with up to 3 of their titles. */
    fun unknownForAi(notes: Notes, tracks: List<Track>, max: Int): List<Pair<String, List<String>>> {
        val out = LinkedHashMap<String, Pair<String, MutableList<String>>>()
        for (t in tracks) {
            val key = firstArtist(t.artist)
            // Only the genuinely unclear: a clear kind learned from radios counts too.
            if (key.isEmpty() || key in notes.fixed || key in notes.ai || key in notes.aiAsked || wordKind(t) != null || notes.artistKind(key) != null) continue
            val entry = out[key]
            if (entry != null) {
                if (entry.second.size < 3 && t.title !in entry.second) entry.second += t.title
            } else if (out.size < max) {
                out[key] = t.artist.split(',', '&', '·').first().trim() to mutableListOf(t.title)
            }
        }
        return out.values.map { it.first to it.second.toList() }
    }

    /** The AI's kinds for the artists in [asked] (as sent), kept; each asked is marked, told or not. */
    fun learnAiKinds(ctx: Context, asked: List<String>, found: Map<String, Kind>) {
        whole.clear()
        val notes = load(ctx)
        for (a in asked) {
            val key = firstArtist(a).takeIf { it.isNotEmpty() } ?: continue
            found[a]?.let { notes.ai[key] = it }
            notes.aiAsked += key
        }
        save(ctx, notes)
    }

    /** How many artists the AI has put in a kind (for the settings). */
    fun aiKindCount(ctx: Context): Int = load(ctx).ai.size

    /** "Recommend more": the song's artist comes up more in Up next and For you. */
    fun recommendMore(ctx: Context, t: Track) {
        val notes = load(ctx)
        notes.hidden -= t.videoId
        firstArtist(t.artist).takeIf { it.isNotEmpty() }?.let { a -> notes.bias[a] = ((notes.bias[a] ?: 0) + 25).coerceAtMost(50) }
        save(ctx, notes)
    }

    /** "Don't recommend": the song is never suggested again, and its artist a little less. */
    fun dontRecommend(ctx: Context, t: Track) {
        val notes = load(ctx)
        notes.hidden += t.videoId
        firstArtist(t.artist).takeIf { it.isNotEmpty() }?.let { a -> notes.bias[a] = ((notes.bias[a] ?: 0) - 20).coerceAtLeast(-60) }
        save(ctx, notes)
    }

    /** The user says the song's artist is of [kind]: kept, and it wins over words and radios. */
    /** Songs already looked at by [playsWhole] (the player asks often near a song's end). */
    private val whole = java.util.concurrent.ConcurrentHashMap<String, Boolean>()

    /** Quran and talks play whole (backlog 47): no automix or crossfade into or out of them, so a
     *  verse or a sentence isn't cut or mixed with music. The same as the PC's. */
    fun playsWhole(ctx: Context, t: Track): Boolean = whole.getOrPut(t.videoId) {
        if (whole.size > 2000) whole.clear()
        load(ctx).kindOf(t).let { it == Kind.Quran || it == Kind.Talk }
    }

    fun correct(ctx: Context, t: Track, kind: Kind) {
        whole.clear()
        val artist = firstArtist(t.artist).takeIf { it.isNotEmpty() } ?: return
        val notes = load(ctx)
        notes.fixed[artist] = kind
        notes.artists[artist] = IntArray(5).also { it[kind.ordinal] = 12 }
        save(ctx, notes)
    }

    /** "Only this kind" (Settings): For you shows only it; null: every kind heard. */
    fun onlyKind(ctx: Context): Kind? = prefs(ctx).getString("only_kind", null)?.let { n -> Kind.entries.firstOrNull { it.name == n } }

    fun setOnlyKind(ctx: Context, kind: Kind?) {
        prefs(ctx).edit().putString("only_kind", kind?.name).apply()
    }

    /**
     * YouTube's home-page items kept to [kinds] (the same as the PC's `keep_kinds`). YouTube puts
     * like with like on a shelf, so a shelf mostly of another kind goes whole. With "Only this
     * kind" ([strict]), a song nothing tells about stays only on a shelf of the kind, or when the
     * kind is songs.
     */
    fun keepKinds(notes: Notes, items: List<Track>, kinds: Collection<Kind>, strict: Boolean): List<Track> {
        val counts = HashMap<String, IntArray>()
        for (t in items) {
            val k = notes.kindOf(t) ?: continue
            val c = counts.getOrPut(t.album) { IntArray(2) }
            if (k in kinds) c[0]++ else c[1]++
        }
        fun otherShelf(album: String) = counts[album]?.let { (fit, other) -> other >= 2 && other * 3 >= fit + other } ?: false
        fun fitShelf(album: String) = counts[album]?.let { (fit, other) -> fit >= 2 && fit * 3 >= 2 * (fit + other) } ?: false
        return items.filter { t ->
            when (val k = notes.kindOf(t)) {
                null -> !otherShelf(t.album) && (!strict || Kind.Songs in kinds || fitShelf(t.album))
                else -> k in kinds
            }
        }
    }

    private class Scored(val t: Track, val points: Int, val artist: String, val liked: Boolean)

    /** The best first, [n] at most: the same artist as the last song loses 20 points (8 for the one before), a liked song only after [likedEvery] others, [perArtist] songs per artist. */
    private fun order(cands: MutableList<Scored>, n: Int, likedEvery: Int, perArtist: Int?): List<Track> {
        val out = mutableListOf<Track>()
        var last0 = ""
        var last1 = ""
        var lastAlbum = ""
        var sinceLiked = 0
        val per = HashMap<String, Int>()
        while (out.size < n) {
            var bestAt = -1
            var bestPoints = Int.MIN_VALUE
            for ((i, s) in cands.withIndex()) {
                if (s.liked && sinceLiked < likedEvery) continue
                if (s.artist.isNotEmpty() && perArtist != null && (per[s.artist] ?: 0) >= perArtist) continue
                val repeat = when {
                    s.artist.isEmpty() -> 0
                    s.artist == last0 -> 20
                    s.artist == last1 -> 8
                    else -> 0
                } + if (s.t.album.isNotEmpty() && s.t.album == lastAlbum) 12 else 0  // variety: the same album back to back
                if (s.points - repeat > bestPoints) {
                    bestPoints = s.points - repeat
                    bestAt = i
                }
            }
            if (bestAt < 0) break
            val s = cands.removeAt(bestAt)
            sinceLiked = if (s.liked) 0 else sinceLiked + 1
            per[s.artist] = (per[s.artist] ?: 0) + 1
            last1 = last0
            last0 = s.artist
            lastAlbum = s.t.album
            out += s.t
        }
        return out
    }

    private const val HOUR = 60L * 60 * 1000
    private const val DAY = 24 * HOUR

    /**
     * Up next for the playing song ([seed]) from its radio: only its kind, songs by its artist and
     * ones like it first, liked songs (same artist or an artist of the radio) one in four at most,
     * nothing in [skip] (played or queued), no song twice. [heard]: first artists heard this
     * session. [playedAt]: when a song was last played (ms, 0: never). Learns from the radio.
     */
    fun upNext(notes: Notes, radio: List<Track>, seed: Track, liked: List<Track>, skip: Set<String>, heard: Set<String>, playedAt: (String) -> Long, now: Long = System.currentTimeMillis(), learned: Outcomes.Learned = Outcomes.Learned(), uniform: () -> Float = { 0.5f }): List<Track> {
        val kind = notes.seedKind(seed, radio)
        notes.learn(kind, seed, radio)
        val seedArtist = firstArtist(seed.artist)
        val seedScript = script(seed)
        val level = discoveryLevel(notes.tried)
        val likedArtists = liked.groupingBy { firstArtist(it.artist) }.eachCount()
        val radioArtists = radio.map { firstArtist(it.artist) }.toSet()
        val ids = mutableSetOf(seed.videoId)
        val keys = mutableSetOf(Radio.sameSongKey(seed))
        val len = radio.size.coerceAtLeast(1)
        val likedOnes = liked.filter { val a = firstArtist(it.artist); a.isNotEmpty() && (a == seedArtist || a in radioArtists) }
        val cands = mutableListOf<Scored>()
        val all = radio.mapIndexed { i, t -> Triple(t, 30 - 30 * i / len, false) } + likedOnes.map { Triple(it, 0, true) }
        for ((t, base, isLiked) in all) {
            if (t.link != null || t.videoId.isEmpty() || t.videoId in skip || t.videoId in notes.hidden) continue
            // Only the seed's kind. A song nothing tells about may come with a radio (a little lower
            // when the seed isn't a song, and only in the seed's writing); a liked one must be known to fit.
            val k = notes.kindOf(t)
            val fit = when {
                k == kind -> 0
                k != null -> continue
                kind == Kind.Songs -> 0
                isLiked || script(t) != seedScript -> continue
                else -> -12
            }
            if (!ids.add(t.videoId) || !keys.add(Radio.sameSongKey(t))) continue
            val artist = firstArtist(t.artist)
            var points = base + fit + (notes.bias[artist] ?: 0) + notes.liking(t, artist, now)
            if (artist.isNotEmpty() && artist == seedArtist) points += 35 else if (artist in heard) points += 10
            // Heard together with the seed's artist in earlier sessions.
            points += notes.together(seedArtist, artist).coerceAtMost(6) * 2
            // Skipped right after the seed's artist before: they don't go one after the other.
            points -= notes.apart(seedArtist, artist).coerceAtMost(3) * 8
            // Familiar or new (the setting).
            points += discoveryPoints(level, t.videoId in notes.tracks, notes.trackPoints(t.videoId, now))
            points += likedArtistPoints(likedArtists[artist] ?: 0)
            val s = script(t)
            if (s == seedScript) points += 12 else if (s != Script.Other && seedScript != Script.Other) points -= 25
            val at = playedAt(t.videoId)
            if (at > 0) {
                val ago = now - at
                if (ago < 12 * HOUR) points -= 50 else if (ago < 3 * DAY) points -= 30
            }
            if (isLiked) points -= 4
            // A song never heard (not by the playing song's artist): a chance drawn from how its
            // artist's songs did (Thompson sampling), so new songs get tried, the promising more.
            if (artist != seedArtist && t.videoId !in notes.tracks) {
                val (good, all) = Outcomes.artistRecord(learned, artist)
                points += ((Outcomes.betaDraw(1 + good, 1 + (all - good).coerceAtLeast(0), uniform) - 0.5f) * 16f).toInt()
            }
            // This session's skips, and the artists heard more on this kind of day and at this time.
            points += Outcomes.sessionPenalty(learned, artist) + Outcomes.dayBoost(learned, artist) + Outcomes.hourBoost(learned, artist)
            points += (0..6).random()
            cands += Scored(t, points, artist, isLiked)
        }
        return order(cands, Int.MAX_VALUE, 3, null)
    }

    /** A song that may go on the home page: the points its source gives, the kind of the radio it came in (null: not from a radio), and whether it's a liked one. */
    class Candidate(val track: Track, val base: Int, val radioKind: Kind?, val liked: Boolean)

    /** The songs of a seed's radio, YouTube's first ones worth the most ([bonus] on top). */
    fun fromRadio(radio: List<Track>, kind: Kind, bonus: Int): List<Candidate> {
        val len = radio.size.coerceAtLeast(1)
        return radio.mapIndexed { i, t -> Candidate(t, bonus + 20 - 20 * i / len, kind, false) }
    }

    /** The kinds the home page shows, from how much each was heard lately: the main one, and a second when it's at least a quarter. */
    /**
     * The Hijri month (1 Muharram ... 9 Ramadan ... 12 Dhu al-Hijjah) of a day, by the tabular
     * Islamic calendar (within a day or so of the moon's sighting). The same as the PC's.
     */
    fun hijriMonth(ms: Long): Int {
        val jd = Math.floorDiv(ms, 86_400_000L) + 2_440_588L
        var l = jd - 1_948_440L + 10_632L
        val n = (l - 1) / 10_631L
        l = l - 10_631L * n + 354L
        val j = ((10_985L - l) / 5_316L) * ((50L * l) / 17_719L) + (l / 5_670L) * ((43L * l) / 15_238L)
        l = l - ((30L - j) / 15L) * ((17_719L * j) / 50L) - (j / 16L) * ((15_238L * j) / 43L) + 29L
        return ((24L * l) / 709L).toInt()
    }

    /**
     * Each kind's weight now for the home page: the season (Muharram and Safar favor Husseini,
     * Ramadan Quran and nasheeds) and what's played at this [hour], as learned.
     */
    fun contextWeights(notes: Notes, now: Long, hour: Int): FloatArray {
        val w = FloatArray(5) { 1f }
        when (hijriMonth(now)) {
            1, 2 -> w[Kind.Husseini.ordinal] *= 1.6f
            9 -> { w[Kind.Quran.ordinal] *= 1.6f; w[Kind.Nasheed.ordinal] *= 1.4f }
        }
        val at = IntArray(5) { notes.hours[it][hour % 24] }
        val total = at.sum()
        if (total >= 5) for (k in 0..4) w[k] *= 1f + 0.8f * at[k] / total
        return w
    }

    fun pageKinds(heard: List<Pair<Kind, Float>>, context: FloatArray = FloatArray(5) { 1f }): List<Kind> {
        val sum = FloatArray(5)
        for ((k, w) in heard) sum[k.ordinal] += w * context[k.ordinal]
        val total = sum.sum()
        if (total <= 0f) return listOf(Kind.Songs)
        val kinds = (0..4).filter { sum[it] > 0f }.sortedByDescending { sum[it] }
        return kinds.filterIndexed { place, i -> place == 0 || (place == 1 && sum[i] >= total * 0.25f) }.map { Kind.entries[it] }
    }

    /**
     * [n] songs of one [kind] for the home page, by points: new songs first, nothing played or
     * shown lately (shown in the last day: only if nothing else is left), at most three by one
     * artist, a liked song after five others at most; nothing in [skip].
     */
    fun forYou(notes: Notes, cands: List<Candidate>, kind: Kind, n: Int, skip: Set<String>, known: Set<String>, topArtists: Set<String>, shown: (String) -> Pair<Int, Long>?, playedAt: (String) -> Long, now: Long = System.currentTimeMillis()): List<Track> {
        val ids = mutableSetOf<String>()
        val keys = mutableSetOf<String>()
        val scored = mutableListOf<Scored>()
        for (c in cands) {
            val t = c.track
            if (t.link != null || t.videoId.isEmpty() || t.videoId in skip || t.videoId in notes.hidden) continue
            val k = notes.kindOf(t) ?: c.radioKind ?: Kind.Songs
            if (k != kind || !ids.add(t.videoId) || !keys.add(Radio.sameSongKey(t))) continue
            val artist = firstArtist(t.artist)
            var points = c.base + (notes.bias[artist] ?: 0) + notes.liking(t, artist, now)
            if (t.videoId !in known) points += 18
            val at = playedAt(t.videoId)
            if (at > 0) {
                val ago = now - at
                if (ago < 3 * DAY) points -= 40 else if (ago < 14 * DAY) points -= 10
            }
            shown(t.videoId)?.let { (times, last) ->
                val ago = now - last
                points -= if (ago < DAY) 60 else if (ago < 3 * DAY) 25 else 0
                if (times >= 3) points -= 10
            }
            if (artist in topArtists) points += 6
            points += (0..8).random()
            scored += Scored(t, points, artist, c.liked)
        }
        return order(scored, n, 5, 3)
    }
}
