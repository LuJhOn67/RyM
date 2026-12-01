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
    fun theNewestFittingModelIsChosen() {
        assertEquals("gemini-3.8-flash", Ai.choose(Ai.Provider.Gemini, listOf("gemini-2.5-flash", "gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-3.9-flash-preview", "gemini-3.8-flash-image", "text-embedding-004", "gemini-3.8-pro")))
        assertEquals("openai/gpt-oss-120b", Ai.choose(Ai.Provider.Groq, listOf("whisper-large-v3", "openai/gpt-oss-20b", "openai/gpt-oss-120b", "meta-llama/llama-prompt-guard-2-86m")))
        assertEquals("openrouter/free", Ai.choose(Ai.Provider.OpenRouter, listOf("meta-llama/llama-3.3-8b:free", "openrouter/free")))
        assertEquals("deepseek-flash", Ai.choose(Ai.Provider.DeepSeek, listOf("deepseek-v4-pro", "deepseek-flash", "deepseek-v4-flash")))
        assertEquals(null, Ai.choose(Ai.Provider.Gemini, emptyList()))
    }

    @Test
    fun modelListsAreRead() {
        val gemini = org.json.JSONObject("""{"object":"list","data":[{"id":"models/gemini-3.8-flash"},{"id":"models/gemini-3.5-flash-lite"}]}""")
        assertEquals(listOf("gemini-3.5-flash-lite", "gemini-3.8-flash"), Ai.modelIds(gemini, Ai.Provider.Gemini))
        val router = org.json.JSONObject("""{"data":[{"id":"x/paid","pricing":{"prompt":"0.000001","completion":"0.000002"}},{"id":"y/free-one","pricing":{"prompt":"0","completion":"0"}},{"id":"z/m:free"},{"id":"openrouter/free"}]}""")
        assertEquals(listOf("openrouter/free", "y/free-one", "z/m:free"), Ai.modelIds(router, Ai.Provider.OpenRouter))
        assertTrue(Ai.modelGone(400, "The model `llama-3.3-70b-versatile` has been decommissioned"))
        assertTrue(!Ai.modelGone(429, "Rate limit reached"))
        assertTrue(Ai.modelBusy(503, "This model is currently experiencing high demand. Please try again later."))
        assertTrue(!Ai.modelBusy(400, "API key not valid"))
        assertTrue(Ai.modelLimited(429, "Resource has been exhausted (e.g. check quota)."))
        assertEquals(44_200L, Ai.limitWaitMs("You exceeded your current quota. Please retry in 43.2s."))
        assertEquals(6 * 3600_000L, Ai.limitWaitMs("Quota exceeded for metric: generate_content_free_tier_requests, limit: 250 per day"))
        assertTrue(Ai.refusesExtras("Invalid JSON payload received. Unknown name \"reasoning_effort\": Cannot find field."))
        assertTrue(!Ai.refusesExtras("API key not valid. Please pass a valid API key."))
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
