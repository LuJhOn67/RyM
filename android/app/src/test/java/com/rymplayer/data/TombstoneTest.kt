package com.rymplayer.data

import java.io.ByteArrayOutputStream
import org.junit.Assert.assertEquals
import org.junit.Test

class TombstoneTest {
    private fun ByteArrayOutputStream.varint(v: Long) {
        var x = v
        while (x >= 0x80) { write((x.toInt() and 0x7f) or 0x80); x = x ushr 7 }
        write(x.toInt())
    }

    /** A protobuf message of (field number, Long | String | ByteArray). */
    private fun msg(vararg fields: Pair<Int, Any>): ByteArray {
        val out = ByteArrayOutputStream()
        for ((n, v) in fields) {
            if (v is Long) {
                out.varint((n shl 3).toLong())
                out.varint(v)
            } else {
                val bytes = if (v is String) v.toByteArray() else v as ByteArray
                out.varint((n shl 3 or 2).toLong())
                out.varint(bytes.size.toLong())
                out.write(bytes)
            }
        }
        return out.toByteArray()
    }

    private fun thread(id: Long, name: String, vararg frames: ByteArray) =
        msg(1 to id, 2 to msg(1 to id, 2 to name, *frames.map { 4 to (it as Any) }.toTypedArray()))

    @Test
    fun keepsWhatNamesTheCrash() {
        val dump = msg(
            2 to "phone/build",
            6 to 300L,
            10 to msg(1 to 6L, 2 to "SIGABRT"),
            14 to "ubsan: sub-overflow",
            16 to thread(7, "FinalizerDaemon", msg(4 to "waits", 6 to "/apex/libart.so")),
            16 to thread(
                300, "OkHttp host",
                msg(1 to 0x1234L, 6 to "/data/app/x==/lib/arm64/libfoo.so", 4 to "decode", 5 to 20L),
                msg(1 to 0xffL, 6 to "/apex/libc.so"),
            ),
        )
        assertEquals(
            "Signal: SIGABRT\nAbort: ubsan: sub-overflow\nThread: OkHttp host\n" +
                "#00 libfoo.so decode+20\n#01 libc.so +0xff",
            Tombstone.summary(dump),
        )
    }

    @Test
    fun brokenOrCutBytesGiveNothingWrong() {
        assertEquals("", Tombstone.summary(ByteArray(0)))
        assertEquals("", Tombstone.summary("not a tombstone at all".toByteArray()))
        val cut = msg(14 to "boom").dropLast(2).toByteArray()
        assertEquals("", Tombstone.summary(cut))
    }
}
