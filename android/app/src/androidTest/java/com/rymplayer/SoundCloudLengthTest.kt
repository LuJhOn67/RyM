package com.rymplayer

import android.media.MediaExtractor
import android.media.MediaFormat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.rymplayer.data.SoundCloud
import com.rymplayer.data.parseDuration
import java.io.File
import kotlin.math.abs
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** SoundCloud's pieces glued together claim the first one's 10 s: a saved song must say its whole length. Needs internet. */
@RunWith(AndroidJUnit4::class)
class SoundCloudLengthTest {
    @Test
    fun aSavedSongHasItsWholeLength() {
        val dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "sc-test").apply { mkdirs() }
        try {
            // Over 40 s: shorter ones are previews of paid songs, or too close to one piece.
            val track = runBlocking { SoundCloud.search("lofi") }.first { (parseDuration(it.duration) ?: 0f) > 40f }
            val from = MediaExtractor().apply { setDataSource(SoundCloud.download(track.videoId, dir).path) }
            val seconds = from.getTrackFormat(0).getLong(MediaFormat.KEY_DURATION) / 1_000_000f
            from.release()
            assertTrue("says $seconds s, the song is ${track.duration}", abs(seconds - parseDuration(track.duration)!!) < 3f)
        } finally {
            dir.deleteRecursively()
        }
    }
}
