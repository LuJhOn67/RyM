package com.rymplayer.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PluginSourcesTest {
    @Test
    fun spotifyLinksAndPages() {
        assertEquals("playlist" to "37i9dQZF1DXcBWIGoYBM5M", Spotify.parseLink("https://open.spotify.com/intl-ar/playlist/37i9dQZF1DXcBWIGoYBM5M?si=ab"))
        assertEquals("album" to "4aawyAB9vmqN3uQ7FjRGTy", Spotify.parseLink("spotify:album:4aawyAB9vmqN3uQ7FjRGTy"))
        assertNull(Spotify.parseLink("https://open.spotify.com/artist/abc"))
        val page = """<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Hits","trackList":[{"title":"Loser","subtitle":"Tame Impala","duration":223069}]}}}}}}</script>"""
        assertEquals(Spotify.SongList("Hits", listOf(Spotify.Wanted("Loser", "Tame Impala", 223.069f))), Spotify.parseEmbed(page))
        val w = Spotify.Wanted("Loser (feat. Someone)", "Tame Impala, Other", 223f)
        val pick = Spotify.best(w, listOf(Track("1", "Loser (Live)", "Cover Band", duration = "4:10"), Track("2", "Loser", "Tame Impala", duration = "3:43")))
        assertEquals("2", pick?.videoId)
        assertNull(Spotify.best(w, listOf(Track("3", "Unrelated", "Nobody", duration = "9:00"))))
    }

    @Test
    fun soundCloudAnswers() {
        assertTrue(SoundCloud.isSoundCloud("sc.42") && !SoundCloud.isSoundCloud("sc.") && !isYouTube("sc.42") && isYouTube("dQw4w9WgXcQ"))
        assertTrue(SoundCloud.isLink("https://soundcloud.com/levity_music/tameflip") && !SoundCloud.isLink("https://youtube.com/x"))
    }
}
