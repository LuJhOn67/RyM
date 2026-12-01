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
    fun kindsGoAsNumberedLinesAndComeBackAsCodes() {
        val asked = listOf("Basim Karbalaei" to listOf("Ya Hussain"), "TV Girl" to emptyList(), "Mishary" to emptyList())
        assertEquals("1: Basim Karbalaei | Ya Hussain\n2: TV Girl\n3: Mishary", Ai.kindsLines(asked))
        val got = Ai.parseKinds("1:H\n2: S\n3:?\n9:Q", asked)
        assertEquals(RamPoints.Kind.Husseini, got["Basim Karbalaei"])
        assertEquals(RamPoints.Kind.Songs, got["TV Girl"])
        assertEquals(2, got.size)
        // Stray words, fences, one line, JSON, or the words written out: the pairs are still read.
        val loose = Ai.parseKinds("Sure! Here you go:\n```\n1:H, 2:S\n3: quran\n```\nHope that helps.", asked)
        assertEquals(3, loose.size)
        assertEquals(RamPoints.Kind.Quran, loose["Mishary"])
        assertEquals(2, Ai.parseKinds("{\"1\":\"H\",\"2\":\"S\"}", asked).size)
        assertTrue(Ai.parseKinds("I can't tell these 3 artists apart.", asked).isEmpty())
        assertTrue(Ai.parseKinds("1: Basim Karbalaei | Ya Hussain", asked).isEmpty())
    }

    @Test
    fun theOrderComesBackAsNumbers() {
        val c = listOf(Track("aaaaaaaaaaa", "A", "x"), Track("bbbbbbbbbbb", "B", "y"), Track("ccccccccccc", "C", "z"))
        assertEquals(listOf("ccccccccccc", "aaaaaaaaaaa"), Ai.parseOrder("3,9,1,3", c))
        assertEquals(listOf("bbbbbbbbbbb", "ccccccccccc", "aaaaaaaaaaa"), Ai.parseOrder("Here are the 3 best:\n2, 3, 1\nEnjoy!", c))
        assertEquals(listOf("bbbbbbbbbbb", "aaaaaaaaaaa"), Ai.parseOrder("```\n[2,1]\n```", c))
        assertEquals(listOf("ccccccccccc", "bbbbbbbbbbb"), Ai.parseOrder("Order: 3 then 2", c))
        assertTrue(Ai.parseOrder("oops", c).isEmpty())
    }

    @Test
    fun picksAreRead() {
        assertEquals(listOf("Lovers Rock" to "TV Girl"), Ai.parsePicks("[[\"Lovers Rock\",\"TV Girl\"],[\"\",\"x\"],[\"only one\"]]"))
        assertEquals(1, Ai.parsePicks("{\"songs\": [{\"title\": \"Lovers Rock\", \"artist\": \"TV Girl\"}]}").size)
    }

    @Test
    fun theLightAndMainModelsAreChosen() {
        val gemini = listOf("gemini-2.5-flash", "gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-3.9-flash-preview", "gemini-3.8-flash-image", "text-embedding-004", "gemini-3.8-pro")
        assertEquals("gemini-3.8-flash", Ai.choose(Ai.Provider.Gemini, gemini))
        assertEquals("gemini-3.5-flash-lite", Ai.chooseLight(Ai.Provider.Gemini, gemini))
        assertEquals("gemini-4-hydrogen", Ai.choose(Ai.Provider.Gemini, listOf("gemini-3.8-flash", "gemini-4-hydrogen")))
        val groq = listOf("whisper-large-v3", "openai/gpt-oss-20b", "openai/gpt-oss-120b")
        assertEquals("openai/gpt-oss-120b", Ai.choose(Ai.Provider.Groq, groq))
        assertEquals("openai/gpt-oss-20b", Ai.chooseLight(Ai.Provider.Groq, groq))
        assertEquals("openrouter/free", Ai.choose(Ai.Provider.OpenRouter, listOf("meta-llama/llama-3.3-8b:free", "openrouter/free")))
        assertEquals("deepseek-flash", Ai.chooseLight(Ai.Provider.DeepSeek, listOf("deepseek-v4-pro", "deepseek-flash")))
        assertEquals(null, Ai.choose(Ai.Provider.Gemini, emptyList()))
    }

    @Test
    fun modelListsAndErrorsAreRead() {
        val gemini = org.json.JSONObject("""{"object":"list","data":[{"id":"models/gemini-3.8-flash"},{"id":"models/gemini-3.5-flash-lite"}]}""")
        assertEquals(listOf("gemini-3.5-flash-lite", "gemini-3.8-flash"), Ai.modelIds(gemini, Ai.Provider.Gemini))
        val router = org.json.JSONObject("""{"data":[{"id":"x/paid","pricing":{"prompt":"0.000001","completion":"0.000002"}},{"id":"y/free-one","pricing":{"prompt":"0","completion":"0"}},{"id":"z/m:free"},{"id":"openrouter/free"}]}""")
        assertEquals(listOf("openrouter/free", "y/free-one", "z/m:free"), Ai.modelIds(router, Ai.Provider.OpenRouter))
        assertTrue(Ai.modelGone(400, "The model `llama-3.3-70b-versatile` has been decommissioned"))
        assertTrue(Ai.modelBusy(503, "This model is currently experiencing high demand. Please try again later."))
        assertTrue(!Ai.modelBusy(400, "API key not valid"))
        assertTrue(Ai.modelLimited(429, "Resource has been exhausted (e.g. check quota)."))
        assertEquals(44_200L, Ai.limitWaitMs("You exceeded your current quota. Please retry in 43.2s."))
        assertEquals(6 * 3600_000L, Ai.limitWaitMs("Quota exceeded for metric: generate_content_free_tier_requests, limit: 250 per day"))
        assertTrue(Ai.refusesExtras("Invalid JSON payload received. Unknown name \"reasoning_effort\": Cannot find field."))
        assertTrue(!Ai.refusesExtras("API key not valid. Please pass a valid API key."))
    }

    @Test
    fun localWordsTellFirstAndTheAiComesAfter() {
        assertEquals(RamPoints.Kind.Quran, RamPoints.wordKind(Track("a", "سورة البقرة", "الشيخ عبد الباسط")))
        assertEquals(RamPoints.Kind.Quran, RamPoints.wordKind(Track("a", "الحلقة الاولى", "الشيخ احمد")))
        assertEquals(RamPoints.Kind.Talk, RamPoints.wordKind(Track("a", "محاضرة عن الصبر", "الشيخ احمد")))
        assertEquals(RamPoints.Kind.Talk, RamPoints.wordKind(Track("a", "Episode 12", "My Podcast")))
        val notes = RamPoints.Notes()
        val reciter = Track("r", "سلام عليك", "Unknown reciter")
        assertEquals(null, notes.kindOf(reciter))
        notes.ai[Radio.firstArtist("Unknown reciter")] = RamPoints.Kind.Husseini
        assertEquals(RamPoints.Kind.Husseini, notes.kindOf(reciter))
        notes.fixed[Radio.firstArtist("Unknown reciter")] = RamPoints.Kind.Songs
        assertEquals(RamPoints.Kind.Songs, notes.kindOf(reciter))
        // Unknown artists are offered once each, with their titles; telling words never go.
        val unknown = RamPoints.unknownForAi(RamPoints.Notes(), listOf(Track("a", "One", "New Band"), Track("b", "Two", "New Band"), Track("c", "لطمية", "Radood")), 10)
        assertEquals(listOf("New Band" to listOf("One", "Two")), unknown)
    }
}
