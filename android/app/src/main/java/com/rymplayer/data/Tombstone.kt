package com.rymplayer.data

/**
 * Android keeps a native crash as a binary "tombstone" (protobuf, `tombstone.proto`), with every
 * thread in it. Read as text it is noise, cut off before the part that matters; this takes out
 * the signal, the abort message and the crashing thread's calls.
 */
object Tombstone {
    private class Field(val number: Int, val value: Long, val bytes: ByteArray?) {
        val text get() = bytes?.decodeToString().orEmpty()
    }

    /** The fields of one message; throws on bytes that aren't one. */
    private fun fields(b: ByteArray): List<Field> {
        var at = 0
        fun varint(): Long {
            var v = 0L
            for (shift in 0..63 step 7) {
                val byte = b[at++].toInt()
                v = v or ((byte and 0x7f).toLong() shl shift)
                if (byte >= 0) return v
            }
            error("number too long")
        }
        val out = mutableListOf<Field>()
        while (at < b.size) {
            val key = varint()
            val number = (key ushr 3).toInt()
            when ((key and 7).toInt()) {
                0 -> out += Field(number, varint(), null)
                1 -> at += 8
                2 -> {
                    val len = varint()
                    require(len >= 0 && len <= b.size - at)
                    out += Field(number, 0, b.copyOfRange(at, at + len.toInt()))
                    at += len.toInt()
                }
                5 -> at += 4
                else -> error("not protobuf")
            }
        }
        require(at == b.size)
        return out
    }

    /** "" when [dump] isn't a whole tombstone. */
    fun summary(dump: ByteArray): String = runCatching {
        val top = fields(dump)
        fun one(number: Int) = top.firstOrNull { it.number == number }
        val lines = mutableListOf<String>()
        one(10)?.bytes?.let { s -> fields(s).firstOrNull { it.number == 2 }?.let { lines += "Signal: ${it.text}" } }
        one(14)?.let { lines += "Abort: ${it.text.take(300)}" }
        val tid = one(6)?.value
        // The threads are a map: each entry is (1: thread id, 2: the thread).
        val crashed = top.filter { it.number == 16 }.map { fields(it.bytes!!) }
            .firstOrNull { entry -> entry.any { it.number == 1 && it.value == tid } }
            ?.firstOrNull { it.number == 2 }?.bytes?.let(::fields)
        if (crashed != null) {
            crashed.firstOrNull { it.number == 2 }?.let { lines += "Thread: ${it.text}" }
            crashed.filter { it.number == 4 }.take(30).forEachIndexed { i, frame ->
                val f = fields(frame.bytes!!)
                val file = f.firstOrNull { it.number == 6 }?.text.orEmpty().substringAfterLast('/')
                val function = f.firstOrNull { it.number == 4 }?.text.orEmpty()
                val offset = f.firstOrNull { it.number == if (function.isEmpty()) 1 else 5 }?.value ?: 0
                val where = if (function.isEmpty()) "+0x${offset.toString(16)}" else "${function.take(200)}+$offset"
                lines += "#${i.toString().padStart(2, '0')} $file $where"
            }
        }
        lines.joinToString("\n")
    }.getOrDefault("")
}
