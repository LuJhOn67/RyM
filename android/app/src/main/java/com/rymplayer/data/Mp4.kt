package com.rymplayer.data

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer

/** [write] fills a file beside [out], which gets its name only once whole: a failure leaves no half file. */
internal fun writeWhole(out: File, write: (File) -> Unit) {
    val making = File(out.parentFile, "${out.name}.making")
    try {
        write(making)
        check(making.renameTo(out)) { "could not keep ${out.name}" }
    } finally {
        making.delete()
    }
}

/**
 * One ordinary MP4 from [inputs] (a file and the kind of track to take from it: "video/" or
 * "audio/"), the samples copied as they are, nothing re-encoded. Joins a picture with its sound,
 * and rewrites a file glued together from pieces, whose header only knows the first piece's length.
 */
internal fun remux(inputs: List<Pair<File, String>>, out: File) = writeWhole(out) { join(inputs, it) }

private fun join(inputs: List<Pair<File, String>>, out: File) {
    val muxer = MediaMuxer(out.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
    val sources = mutableListOf<Pair<MediaExtractor, Int>>()
    var size = 4 shl 20
    try {
        for ((file, kind) in inputs) {
            val from = MediaExtractor().apply { setDataSource(file.path) }
            val track = (0 until from.trackCount).first { from.getTrackFormat(it).getString(MediaFormat.KEY_MIME).orEmpty().startsWith(kind) }
            from.selectTrack(track)
            val format = from.getTrackFormat(track)
            if (format.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) size = maxOf(size, format.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE))
            sources += from to muxer.addTrack(format)
        }
        muxer.start()
        val buffer = ByteBuffer.allocate(size)
        val info = MediaCodec.BufferInfo()
        while (true) {
            // The earlier sample goes next, so picture and sound sit together in the file.
            val (from, track) = sources.filter { it.first.sampleTime >= 0 }.minByOrNull { it.first.sampleTime } ?: break
            val read = from.readSampleData(buffer, 0)
            if (read < 0) break
            val key = if (from.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
            info.set(0, read, from.sampleTime, key)
            muxer.writeSampleData(track, buffer, info)
            from.advance()
        }
        muxer.stop()
    } finally {
        sources.forEach { it.first.release() }
        muxer.release()
    }
}
