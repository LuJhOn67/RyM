package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WordTimesTest {
    @Test
    fun enhancedLrcGivesWordsAndCleanLines() {
        val (lines, words) = WordTimes.parseEnhanced("[00:01.00]<00:01.00>Hello <00:01.50>dear <00:02.00>world\n[00:03.00]plain line")
        assertEquals(listOf(1f to "Hello dear world", 3f to "plain line"), lines)
        assertEquals(listOf(1f to "Hello ", 1.5f to "dear ", 2f to "world"), words[0])
        assertTrue(words[1].isEmpty())
        assertTrue(WordTimes.parseEnhanced("[00:01.00]just a line").second.isEmpty())
    }

    @Test
    fun yrcAndKrcGiveWords() {
        val (l, w) = WordTimes.parseTimed("{\"t\":0}\n[16210,3460](16210,670,0)Hello (16880,410,0)world")
        assertEquals(listOf(16.21f to "Hello world"), l)
        assertEquals(listOf(16.21f to "Hello ", 16.88f to "world"), w[0])
        val (l2, w2) = WordTimes.parseTimed("[ar:Someone]\n[1000,2000]<0,500,0>こん<500,500,0>にちは")
        assertEquals(listOf(1f to "こんにちは"), l2)
        assertEquals(listOf(1f to "こん", 1.5f to "にちは"), w2[0])
    }

    @Test
    fun theSungPartGrowsLetterByLetter() {
        val words = listOf(1f to "Hello ", 2f to "world")
        assertEquals(0f, WordTimes.sungChars(words, 3f, 0.5f), 0.01f)
        assertEquals(6f, WordTimes.sungChars(words, 3f, 2f), 0.01f)
        assertEquals(8.5f, WordTimes.sungChars(words, 3f, 2.5f), 0.01f)
        assertEquals(11f, WordTimes.sungChars(words, 3f, 9f), 0.01f)
        // The last word doesn't crawl through a long break before the next line.
        assertEquals(11f, WordTimes.sungChars(words, 30f, 4.6f), 0.01f)
    }

    @Test
    fun krcUnscrambles() {
        val key = intArrayOf(64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105)
        val deflater = java.util.zip.Deflater()
        deflater.setInput("[1000,2000]<0,500,0>hi".toByteArray())
        deflater.finish()
        val buf = ByteArray(256)
        val n = deflater.deflate(buf)
        val raw = "krc1".toByteArray() + ByteArray(n) { i -> (buf[i].toInt() xor key[i % key.size]).toByte() }
        assertEquals("[1000,2000]<0,500,0>hi", WordTimes.decodeKrc(raw))
        assertNull(WordTimes.decodeKrc("nope".toByteArray()))
    }

    @Test
    fun lyricLinesFadeAndSoftenWithDistance() {
        assertEquals(1f, lyricAlpha(5, 5), 0.01f)
        assertEquals(0f, lyricBlur(5, 5), 0.01f)
        // The line just sung is already farther than the one coming.
        assertTrue(lyricAlpha(4, 5) < lyricAlpha(6, 5))
        assertTrue(lyricBlur(4, 5) > lyricBlur(6, 5))
        assertEquals(0.2f, lyricAlpha(40, 5), 0.01f)
        assertEquals(12f, lyricBlur(40, 5), 0.01f)
        // Before the first line: even and clear.
        assertEquals(0.5f, lyricAlpha(3, null), 0.01f)
        assertEquals(0f, lyricBlur(3, null), 0.01f)
    }
}
