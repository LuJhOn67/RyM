package com.rymplayer.playback

import com.rymplayer.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkTest {
    @Test
    fun songsFromAfarAreOnlyIds() {
        org.junit.Assert.assertTrue(Link.idFromAfar("dQw4w9WgXcQ"))
        org.junit.Assert.assertFalse(Link.idFromAfar(""))
        org.junit.Assert.assertFalse(Link.idFromAfar("../../x"))
        org.junit.Assert.assertFalse(Link.idFromAfar("/sdcard/Music/x.mp3"))
    }

    @Test
    fun theSameKeyAsThePc() {
        // src/link.rs's test gives this for the same account.
        // The PC's link::key_from_ids gives the same, whichever way the id is written.
        assertEquals("ba0f8c7fff7d9e08", Link.keyFromIds(listOf("PLa")))
        assertEquals(Link.keyFromIds(listOf("PLa")), Link.keyFromIds(listOf("VLPLb", "VLPLa")))
        assertEquals(null, Link.keyFromIds(emptyList()))
        assertEquals("the PC's link::tag for this key", "7db69811bf06c5c0", Link.tag("b3827702b3d0f98e"))
    }

    @Test
    fun theNoteCarriesTheTagNeverTheKey() {
        Link.account = "b3827702b3d0f98e"
        Link.snapshot = null
        val note = Link.note("Pixel", 5000).toString()
        assertTrue(note, "b3827702b3d0f98e" !in note && Link.tag("b3827702b3d0f98e") in note)
        assertTrue(Link.sameAccount(Link.tag("k"), "k"))
        assertTrue("the bare key is never taken", !Link.sameAccount("k", "k"))
        assertTrue(!Link.sameAccount(Link.tag("k"), "other"))
    }

    @Test
    fun signedRequests() {
        // src/link.rs's signed_requests_expire checks the same proof.
        assertEquals("950aa0d5647b3d22", Link.proof("k", "/state?t=1000"))
        assertTrue(Link.verified("k", "/state?t=1000&account=950aa0d5647b3d22", 1000))
        assertTrue("too old", !Link.verified("k", "/state?t=1000&account=950aa0d5647b3d22", 1200))
        assertTrue("another account", !Link.verified("other", "/state?t=1000&account=950aa0d5647b3d22", 1000))
        assertTrue("the bare key", !Link.verified("k", "/state?account=k", 1000))
        assertTrue(Link.firstTime("/state?t=1000&n=7&account=abc", 1000))
        assertTrue("the same request sent again", !Link.firstTime("/state?t=1000&n=7&account=abc", 1010))
    }

    @Test
    fun notesAndState() {
        Link.account = null
        Link.snapshot = null
        assertNull("nothing is sent while signed out", Link.note("Pixel", 5000))
        Link.account = "b3827702b3d0f98e"
        val songs = listOf(Track("aaaaaaaaaaa", "A", "X"), Track("bbbbbbbbbbb", "B", "Y"))
        Link.snapshot = Link.Snapshot(songs, 1, 30_000, System.currentTimeMillis() - 2_000, playing = true, speed = 1f)
        val note = Link.note("Pixel", 5000).toString()
        assertTrue(note, "\"playing\":true" in note && "\"video_id\":\"bbbbbbbbbbb\"" in note && "\"port\":5000" in note)
        val state = Link.state().toString()
        assertTrue(state, "\"current\":1" in state && "\"video_id\":\"aaaaaaaaaaa\"" in state)
        // Two seconds playing since the snapshot: about 32 s in.
        assertEquals(32f, Link.snapshot!!.position(), 0.3f)
    }
}
