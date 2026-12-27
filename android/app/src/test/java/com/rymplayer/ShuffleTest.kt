package com.rymplayer

import com.rymplayer.playback.shuffledAfter
import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.random.Random

class ShuffleTest {
    @Test
    fun onlyTheSongsAfterThePlayingOneAreMixed() {
        val queue = (0..9).toList()
        val mixed = shuffledAfter(queue, 3, Random(1))
        assertEquals(queue.take(4), mixed.take(4))
        assertEquals(queue.drop(4).toSet(), mixed.drop(4).toSet())
        assert(mixed != queue)
        assertEquals(queue, shuffledAfter(queue, 9, Random(1)))
        assertEquals(emptyList<Int>(), shuffledAfter(emptyList<Int>(), -1, Random(1)))
    }
}
