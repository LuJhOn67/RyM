package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Which picture file a video download takes: heights stand for the streams. */
class LinkDownloadTest {
    private fun pick(ready: List<Int>, split: List<Int>, height: Int) = pickVideo(ready, split, height) { it }

    @Test
    fun picture() {
        assertEquals("a sharper picture apart: take it and join the sound", 720 to true, pick(listOf(360), listOf(1080, 720), 720))
        assertEquals("1080 asked", 1080 to true, pick(listOf(360), listOf(1080, 720), 1080))
        assertEquals("a ready file as good: nothing to join", 720 to false, pick(listOf(720), listOf(720), 1080))
        assertEquals("only ready files", 360 to false, pick(listOf(360), emptyList(), 1080))
        assertEquals("all too big: the smallest ready one", 480 to false, pick(listOf(720, 480), emptyList(), 360))
        assertNull(pick(emptyList(), listOf(1080), 720))
    }
}
