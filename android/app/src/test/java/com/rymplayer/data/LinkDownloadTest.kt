package com.rymplayer.data

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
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

    private fun tempDir() = File.createTempFile("rym", "").apply { delete(); mkdirs(); deleteOnExit() }

    /** Android's file names end at 255 bytes; a Japanese letter is 3 of them. */
    @Test
    fun longTitlesFitAFileName() {
        assertEquals("AC_DC [id]", linkName("AC/DC", "id"))
        for (title in listOf("\u3042".repeat(100), "a" + "\uD83D\uDE00".repeat(80))) {
            val name = linkName(title, "abc")
            assertTrue("too long: ${name.toByteArray().size} bytes", name.toByteArray().size <= 200)
            assertTrue(name.endsWith(" [abc]"))
            assertEquals("no half letter left", name, String(name.toByteArray()))
        }
    }

    @Test
    fun twoDownloadsNeverShareAFolder() {
        val root = tempDir()
        inOwnFolder(root) { first ->
            File(first, "picture.part").writeText("first")
            inOwnFolder(root) { second ->
                assertNotEquals(first, second)
                File(second, "picture.part").writeText("second")
            }
            assertEquals("first", File(first, "picture.part").readText())
        }
        assertEquals("nothing left behind", 0, root.listFiles().orEmpty().size)
    }

    @Test
    fun aFailedWriteLeavesNoFile() {
        val dir = tempDir()
        val out = File(dir, "sc.1.m4a")
        runCatching { writeWhole(out) { it.writeText("half"); error("stopped") } }
        assertEquals(0, dir.listFiles().orEmpty().size)
        writeWhole(out) { it.writeText("whole") }
        assertEquals("whole", out.readText())
    }
}
