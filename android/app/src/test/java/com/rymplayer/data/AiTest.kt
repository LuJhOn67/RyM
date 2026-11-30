package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AiTest {
    @Test
    fun jsonIsFoundInAnyAnswer() {
        assertEquals(1, (Ai.jsonIn("{\"a\":1}") as org.json.JSONObject).getInt("a"))
        assertEquals(2, (Ai.jsonIn("Sure!\n```json\n{\"a\": 2}\n```\nEnjoy.") as org.json.JSONObject).getInt("a"))
        assertTrue(Ai.jsonIn("[1,2]") is org.json.JSONArray)
        assertEquals(null, Ai.jsonIn("no json here"))
    }

    @Test
    fun kindsAreReadBackToTheNamesGiven() {
        val asked = listOf("Basim Karbalaei" to listOf("Ya Hussain"), "TV Girl" to emptyList())
        val got = Ai.parseKinds("{\"basim karbalaei\": \"Husseini\", \"TV Girl\": \"songs\", \"Someone else\": \"quran\"}", asked)
        assertEquals(RamPoints.Kind.Husseini, got["Basim Karbalaei"])
        assertEquals(RamPoints.Kind.Songs, got["TV Girl"])
        assertEquals(2, got.size)
        assertTrue(Ai.parseKinds("{\"TV Girl\": \"unknown\"}", asked).isEmpty())
    }

    @Test
    fun theOrderKeepsOnlyGivenIdsOnce() {
        val ids = listOf("aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc")
        assertEquals(listOf("ccccccccccc", "aaaaaaaaaaa"), Ai.parseOrder("{\"order\": [\"ccccccccccc\", \"zzzzzzzzzzz\", \"aaaaaaaaaaa\", \"ccccccccccc\"]}", ids))
        assertEquals(listOf("bbbbbbbbbbb"), Ai.parseOrder("[\"bbbbbbbbbbb\"]", ids))
    }

    @Test
    fun picksAreRead() {
        assertEquals(listOf("Lovers Rock" to "TV Girl"), Ai.parsePicks("{\"songs\": [{\"title\": \"Lovers Rock\", \"artist\": \"TV Girl\"}, {\"title\": \"\", \"artist\": \"x\"}, {\"artist\": \"no title\"}]}"))
    }

    @Test
    fun theAisKindCountsAfterTheUsersAndTheWords() {
        val notes = RamPoints.Notes()
        val reciter = Track("r", "سلام عليك", "Unknown reciter")
        assertEquals(null, notes.kindOf(reciter))
        notes.ai[Radio.firstArtist("Unknown reciter")] = RamPoints.Kind.Husseini
        assertEquals(RamPoints.Kind.Husseini, notes.kindOf(reciter))
        notes.fixed[Radio.firstArtist("Unknown reciter")] = RamPoints.Kind.Songs
        assertEquals(RamPoints.Kind.Songs, notes.kindOf(reciter))
        // Unknown artists are offered once each, with their titles.
        val unknown = RamPoints.unknownForAi(RamPoints.Notes(), listOf(Track("a", "One", "New Band"), Track("b", "Two", "New Band"), Track("c", "لطمية", "Radood")), 10)
        assertEquals(listOf("New Band" to listOf("One", "Two")), unknown)
    }
}
