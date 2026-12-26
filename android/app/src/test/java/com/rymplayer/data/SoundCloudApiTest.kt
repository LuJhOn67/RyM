package com.rymplayer.data

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

/** SoundCloud's own API, read without yt-dlp: the same rules as the PC apps'. */
class SoundCloudApiTest {
    private fun json(text: String) = Json.parseToJsonElement(text)

    @Test fun theVisitorsClientIdIsFound() {
        val id = "abcdefghij0123456789ABCDEFGHIJ12"
        assertEquals(id, SoundCloud.clientIdIn("""x,{"hydratable":"apiClient","data":{"id":"$id","isExpiring":false}}"""))
        assertEquals(id, SoundCloud.clientIdIn("""a={client_id:"$id",env:1}"""))
        assertNull(SoundCloud.clientIdIn("""client_id:"short" """))
    }

    @Test fun aSongFromTheApi() {
        val t = SoundCloud.apiTrack(json("""{"id":123,"title":"Song","full_duration":200000,"publisher_metadata":null,
            "user":{"username":"Maker","avatar_url":"https://i/a-large.jpg"},"artwork_url":null}"""))!!
        assertEquals(listOf("sc.123", "Song", "Maker", "3:20", "https://i/a-t500x500.jpg"), listOf(t.videoId, t.title, t.artist, t.duration, t.thumb))
        assertNull("a Go+ preview", SoundCloud.apiTrack(json("""{"id":1,"title":"x","policy":"SNIP","duration":90000}""")))
        assertNull("30 seconds", SoundCloud.apiTrack(json("""{"id":1,"title":"x","duration":30000}""")))
    }

    @Test fun theBestWholeStreamIsChosen() {
        fun one(preset: String, protocol: String, mime: String, snipped: Boolean = false) =
            """{"preset":"$preset","url":"u/$preset/$protocol","snipped":$snipped,"format":{"protocol":"$protocol","mime_type":"$mime"}}"""
        val all = listOf(one("aac_160k", "ctr-encrypted-hls", "audio/mp4"), one("mp3_1_0", "hls", "audio/mpeg"),
            one("mp3_1_0", "progressive", "audio/mpeg"), one("aac_160k", "hls", "audio/mp4", snipped = true))
        val s = SoundCloud.choose(json("""{"media":{"transcodings":[${all.joinToString(",")}]}}"""))!!
        assertEquals(Triple("u/mp3_1_0/progressive", false, "mp3"), s)
        assertNull(SoundCloud.choose(json("""{"media":{"transcodings":[]}}""")))
    }

    @Test fun thePiecesOfAPlaylistInOrder() {
        val got = SoundCloud.pieces("#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:1,\n1.m4s\n#EXTINF:1,\nhttps://other/2.m4s\n", "https://host/a/playlist.m3u8?t=1")
        assertEquals(listOf("https://host/a/init.mp4", "https://host/a/1.m4s", "https://other/2.m4s"), got)
        assertThrows(IllegalArgumentException::class.java) { SoundCloud.pieces("#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n1.ts", "https://host/p.m3u8") }
    }
}
