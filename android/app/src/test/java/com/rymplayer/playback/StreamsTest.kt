package com.rymplayer.playback

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Kept songs are found by song and format: two formats of one song never share bytes. */
class SongCacheKeyTest {
    @Test
    fun keysBySongAndFormat() {
        assertEquals("abc/140", SongCache.keyFor("abc", "https://rr1---sn-x.googlevideo.com/videoplayback?expire=1&itag=140&mime=audio"))
        assertEquals("abc/251", SongCache.keyFor("abc", "https://rr1---sn-x.googlevideo.com/videoplayback?itag=251"))
        assertEquals("the offline link keeps its key", "abc/140", SongCache.keyFor("abc", "https://cache.rym/abc/140"))
        assertEquals(null, SongCache.keyFor("abc", "https://example.com/song.mp3?itag=140"))
        assertEquals(null, SongCache.keyFor("abc", "content://media/external/audio/media/1"))
        assertEquals(null, SongCache.keyFor("abc", "https://rr1.googlevideo.com/videoplayback?mime=audio"))
    }
}

class DownloadNameTest {
    @Test
    fun safeNames() {
        assertEquals("AC_DC - What_ _Live_", com.rymplayer.data.Downloads.safeName("AC/DC - What? <Live>"))
        assertEquals("A - Song", com.rymplayer.data.Downloads.safeName("A - Song..."))
    }
}

/** A player item keeps the first link it got; after a newer one replaced it, retries must still recover. */
class LinkRenewalTest {
    private fun link(n: Int, itag: Int = 251) = "https://rr1---sn-x.googlevideo.com/videoplayback?itag=$itag&clen=1000&n=$n"

    /** What a lookup does: the newest link is kept for the song. */
    private fun lookUp(url: String): (String) -> String = { id -> url.also { Streams.keep(id, it, "webm") } }

    @Test
    fun aRetryOfTheFirstLinkStartsWithTheNewestOne() {
        Streams.keep("a", link(1), "webm")
        assertEquals(link(2), Streams.renewedLink(link(1), lookUp(link(2))))
        assertEquals(link(2), Streams.currentLink(link(1)))
        assertEquals("the newer one can be renewed too", link(3), Streams.renewedLink(link(2), lookUp(link(3))))
        assertEquals(link(3), Streams.currentLink(link(1)))
    }

    @Test
    fun theFirstLinkIsRenewedAfterTheSavedOneWasForgotten() {
        Streams.keep("b", link(4), "webm")
        Streams.forgetLink("b")
        assertEquals(link(4), Streams.currentLink(link(4)))
        assertEquals(link(5), Streams.renewedLink(link(4), lookUp(link(5))))
    }

    @Test
    fun anotherFileIsNeverSwappedIn() {
        Streams.keep("c", link(6), "webm")
        assertNull(Streams.renewedLink(link(6), lookUp(link(7, itag = 140))))
        assertEquals(link(6), Streams.currentLink(link(6)))
    }
}

/** Ranged download against a local server that answers Range requests (cutting some short). */
class RangedSaveTest {
    @Test
    fun savesWholeFileInRanges() {
        val data = ByteArray((4 shl 20) * 2 + 12345) { (it * 7 % 251).toByte() }
        val server = java.net.ServerSocket(0)
        val agents = java.util.Collections.synchronizedList(mutableListOf<String>())
        Thread {
            var n = 0
            while (!server.isClosed) {
                val s = runCatching { server.accept() }.getOrNull() ?: break
                s.use { sock ->
                    val reader = sock.getInputStream().bufferedReader()
                    var range: Pair<Int, Int>? = null
                    while (true) {
                        val line = reader.readLine() ?: break
                        if (line.isEmpty()) break
                        if (line.lowercase().startsWith("range: bytes=")) {
                            val (a, b) = line.substringAfter('=').split('-')
                            range = a.trim().toInt() to b.trim().toInt()
                        }
                        if (line.lowercase().startsWith("user-agent:")) agents += line.substringAfter(':').trim()
                    }
                    val (a, b0) = range ?: (0 to data.size - 1)
                    val b = minOf(b0, data.size - 1).let { if (n++ % 3 == 2 && it - a > 2000) it - 1000 else it }
                    val out = sock.getOutputStream()
                    out.write("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes $a-$b/${data.size}\r\nContent-Length: ${b - a + 1}\r\nConnection: close\r\n\r\n".toByteArray())
                    out.write(data, a, b - a + 1)
                    out.flush()
                }
            }
        }.start()
        val file = java.io.File.createTempFile("rym", ".webm")
        try {
            Streams.save("http://127.0.0.1:${server.localPort}/audio", "test-agent", file)
            org.junit.Assert.assertArrayEquals(data, file.readBytes())
            org.junit.Assert.assertTrue(agents.isNotEmpty() && agents.all { it == "test-agent" })
        } finally {
            server.close()
            file.delete()
        }
    }
}
