package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class OutcomesTest {
    private fun end(artist: String, good: Boolean, hour: Int, weekday: Int) = """{"artist":"$artist","good":$good,"hour":$hour,"weekday":$weekday}"""

    @Test
    fun anArtistHeardAtNightComesUpAtNight() {
        val lines = List(5) { end("a", true, 1, 2) } + List(5) { end("a", true, 23, 2) } + List(6) { end("a", false, 9, 2) }
        val (days, hours) = Outcomes.kindsOf(lines)
        assertEquals(6, Outcomes.hourBoost(Outcomes.Learned(days, hours, hour = 2), "a"))
        assertEquals(-4, Outcomes.hourBoost(Outcomes.Learned(days, hours, hour = 10), "a"))
        assertEquals(0, Outcomes.hourBoost(Outcomes.Learned(days, hours, hour = 14), "a"))
        assertEquals(0, Outcomes.hourBoost(Outcomes.Learned(days, hours, hour = 2), "nobody"))
    }

    @Test
    fun anArtistHeardMoreOnWeekendsIsLiftedThen() {
        val lines = (0 until 8).flatMap { i -> listOf(end("a", true, 12, 5), end("a", i % 4 == 0, 12, 2)) }
        val (days, hours) = Outcomes.kindsOf(lines)
        assertEquals(6, Outcomes.dayBoost(Outcomes.Learned(days, hours, weekday = 5), "a"))
        assertEquals(-4, Outcomes.dayBoost(Outcomes.Learned(days, hours, weekday = 2), "a"))
        assertEquals(10 to 16, Outcomes.artistRecord(Outcomes.Learned(days, hours), "a"))
    }

    @Test
    fun skippedTwiceThisSessionKeepsTheArtistOff() {
        assertEquals(-25, Outcomes.sessionPenalty(Outcomes.Learned(sessionSkips = mapOf("a" to 2)), "a"))
        assertEquals(-8, Outcomes.sessionPenalty(Outcomes.Learned(sessionSkips = mapOf("a" to 1)), "a"))
        assertEquals(0, Outcomes.sessionPenalty(Outcomes.Learned(sessionSkips = mapOf("a" to 1)), "b"))
    }

    @Test
    fun betaDrawsFollowTheRecord() {
        val rng = java.util.Random(12345)
        val good = List(400) { Outcomes.betaDraw(40, 2) { rng.nextFloat() } }.average()
        val bad = List(400) { Outcomes.betaDraw(2, 40) { rng.nextFloat() } }.average()
        assertTrue("$good $bad", good > 0.8 && bad < 0.2)
    }

    @Test
    fun theSameAlbumBackToBackLosesItsTurn() {
        val notes = RamPoints.Notes()
        val seed = Track("s", "Seed", "Z")
        // Ten in the radio: three points apart; the rest in another writing, far below.
        val radio = listOf(Track("a1", "A1", "A", album = "One"), Track("a2", "A2", "B", album = "One"), Track("c", "C", "C", album = "Two")) +
            (3 until 10).map { Track("f$it", "أغنية $it", "F$it") }
        val out = RamPoints.upNext(notes, radio, seed, emptyList(), emptySet(), emptySet(), { 0L })
        assertTrue(out.map { it.videoId }.toString(), out.zipWithNext().none { (x, y) -> x.album == "One" && y.album == "One" })
    }
}
