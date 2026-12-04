package com.rymplayer.data

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The same rules as the PC apps' ytmusicapi tests. */
class YtMusicApiTest {
    private suspend fun run(new: suspend () -> List<Int>, builtin: List<Int>): List<Int> =
        YtMusicApi.hybrid("test", { it.isNotEmpty() }, new) { builtin }

    @Test
    fun autoFallsBack() = runBlocking {
        YtMusicApi.useEngine(YtMusicApi.Engine.Auto)
        // The built-in engine first: ytmusicapi (Python) isn't even started when it answers.
        assertEquals(listOf(1), run({ error("never asked") }, listOf(1)))
        assertEquals("the built-in answer wins", listOf(4), run({ listOf(3) }, listOf(4)))
        assertEquals("nothing built-in: ytmusicapi", listOf(3), run({ listOf(3) }, emptyList()))
        assertEquals("both empty: empty", emptyList<Int>(), run({ emptyList() }, emptyList()))
        assertEquals("ytmusicapi down: the built-in (empty) answer", emptyList<Int>(), run({ error("down") }, emptyList()))
        assertEquals(
            "built-in broke: ytmusicapi",
            listOf(5),
            YtMusicApi.hybrid("test", { it.isNotEmpty() }, { listOf(5) }) { error("built-in broke") },
        )
        YtMusicApi.useEngine(YtMusicApi.Engine.Builtin)
        assertEquals("rollback skips ytmusicapi", listOf(4), run({ listOf(3) }, listOf(4)))
        YtMusicApi.useEngine(YtMusicApi.Engine.YtMusicApi)
        assertTrue("forced: no fallback", runCatching { run({ error("down") }, listOf(4)) }.isFailure)
        YtMusicApi.useEngine(YtMusicApi.Engine.Auto)
    }

    /** The phone's copy of the bridge is the PC's (assets/ytm_bridge.py at the repo's root). */
    @Test
    fun bridgeMatchesThePc() {
        val phone = File("src/main/assets/ytm_bridge.py").readText().replace("\r\n", "\n")
        val pc = File("../../assets/ytm_bridge.py").readText().replace("\r\n", "\n")
        assertEquals(pc, phone)
    }

    @Test
    fun aGitHubBuildIsntSwappedForAnOlderRelease() {
        val n = YtMusicApi::numbers
        assertTrue("main ahead of PyPI stays", n("1.12.5.dev3+g28e00ddc0") > n("1.12.4"))
        assertEquals("the release of the same number still replaces it", n("1.12.5"), n("1.12.5.dev3+g28e00ddc0"))
        assertTrue(n("1.13") > n("1.12.5.dev3"))
        assertTrue(n("2.0.0") > n("1.999.999"))
    }
}
