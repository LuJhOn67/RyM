package com.rymplayer.playback

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit

/**
 * Lets the player stream YouTube audio the way the downloads fetch it: bounded 4 MB `Range`
 * requests with the right user agent, one after the other. Playback starts as soon as the first
 * bytes arrive, and seeking opens a new range where it lands.
 */
@OptIn(UnstableApi::class)
class RangedHttpDataSource private constructor(private val http: OkHttpClient) : BaseDataSource(true) {
    class Factory : DataSource.Factory {
        override fun createDataSource(): DataSource = RangedHttpDataSource(client)
    }

    private var uri: Uri? = null
    private var url = ""
    private var agent = ""
    private var spec: DataSpec? = null
    private var response: Response? = null
    private var body: InputStream? = null
    /** Next byte to read, end of the open range (exclusive), and the whole file's size. */
    private var pos = 0L
    private var end = 0L
    private var total = C.LENGTH_UNSET.toLong()
    private var remaining = C.LENGTH_UNSET.toLong()

    /** The link was renewed and nothing has come from it yet (a second refusal in a row is a real error). */
    private var renewed = false

    private var started = false

    override fun open(dataSpec: DataSpec): Long {
        spec = dataSpec
        uri = dataSpec.uri
        url = Streams.currentLink(dataSpec.uri.toString())
        renewed = false
        agent = Streams.userAgentFor(url)
        transferInitializing(dataSpec)
        pos = dataSpec.position
        openRange()
        transferStarted(dataSpec)
        started = true
        remaining = when {
            dataSpec.length != C.LENGTH_UNSET.toLong() -> dataSpec.length
            total > 0 -> total - dataSpec.position
            else -> C.LENGTH_UNSET.toLong()
        }
        return remaining
    }

    /** For the timing log: when the open range was asked for, its first byte, and bytes read from it. */
    private var asked = 0L
    private var rangeStart = 0L

    /** The next range, asked for while this one is read, so there's no wait between ranges. */
    private class Ahead(val start: Long, val call: okhttp3.Call, val result: java.util.concurrent.Future<Response>)
    private var ahead: Ahead? = null

    private fun request(at: Long): Request = Request.Builder().url(url)
        .header("User-Agent", agent)
        .header("Range", "bytes=$at-${at + Streams.RANGE - 1}")
        .build()

    private fun askAhead() {
        if (total <= 0 || end >= total) return
        val call = http.newCall(request(end))
        ahead = Ahead(end, call, pool.submit<Response> { call.execute() })
    }

    private fun dropAhead() {
        ahead?.let { a ->
            a.call.cancel()
            if (a.result.isDone) runCatching { a.result.get().close() }
        }
        ahead = null
    }

    private fun openRange() {
        closeRange()
        asked = System.currentTimeMillis()
        rangeStart = pos
        val waiting = ahead?.takeIf { it.start == pos }
        val r = if (waiting != null) {
            ahead = null
            try {
                waiting.result.get()
            } catch (e: java.util.concurrent.ExecutionException) {
                throw (e.cause as? IOException) ?: IOException(e.cause)
            }
        } else {
            dropAhead()
            http.newCall(request(pos)).execute()
        }
        android.util.Log.w("RyM", "timing: range at $pos answered in ${System.currentTimeMillis() - asked} ms (HTTP ${r.code})")
        if (r.code != 200 && r.code != 206) {
            r.close()
            // The link stopped working mid-song (YouTube cuts some links after their first part):
            // a fresh link for the same file, and on from the same byte.
            if (renew()) return openRange()
            throw IOException("link refused (HTTP ${r.code})")
        }
        val length = r.body?.contentLength() ?: -1
        if (r.code == 206) {
            total = r.header("Content-Range")?.substringAfter('/')?.toLongOrNull() ?: total
            end = if (length >= 0) pos + length else Long.MAX_VALUE
        } else {
            // The whole file came back: skip to where we are.
            total = if (length >= 0) length else total
            end = if (total > 0) total else Long.MAX_VALUE
            r.body?.byteStream()?.skip(pos)
        }
        response = r
        body = r.body?.byteStream()
        if (r.code == 206) askAhead()
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        if (length == 0) return 0
        if (remaining == 0L || (total > 0 && pos >= total)) return C.RESULT_END_OF_INPUT
        if (pos >= end) openRange()
        val want = if (remaining != C.LENGTH_UNSET.toLong()) minOf(length.toLong(), remaining).toInt() else length
        val n = body?.read(buffer, offset, want) ?: -1
        if (n == -1) {
            if (total > 0 && pos < total) {
                // The range ended early: ask again from here (a range that gives nothing at all
                // twice running means the link died: a fresh one).
                if (pos == rangeStart && !renew()) throw IOException("the link gave no data at byte $pos of $total")
                end = pos
                return read(buffer, offset, length)
            }
            // Never "the song ended" before its end: the player would skip to the next song.
            if (total <= 0 && remaining != C.LENGTH_UNSET.toLong() && remaining > 0) throw IOException("the stream stopped $remaining bytes early")
            return C.RESULT_END_OF_INPUT
        }
        pos += n
        renewed = false
        if (remaining != C.LENGTH_UNSET.toLong()) remaining -= n
        bytesTransferred(n)
        return n
    }

    override fun getUri(): Uri? = uri

    /** Swaps in a fresh link for the same file, once per open; false when there isn't one. */
    private fun renew(): Boolean {
        if (renewed) return false
        renewed = true
        dropAhead()
        val fresh = Streams.renewedLink(url) ?: return false
        android.util.Log.w("RyM", "link renewed mid-song")
        url = fresh
        agent = Streams.userAgentFor(fresh)
        return true
    }

    private fun closeRange() {
        val got = pos - rangeStart
        if (response != null && got > 0) {
            val ms = (System.currentTimeMillis() - asked).coerceAtLeast(1)
            android.util.Log.w("RyM", "timing: range read ${got / 1024} KB in $ms ms (${got / ms} KB/s)")
        }
        runCatching { body?.close() }
        runCatching { response?.close() }
        body = null
        response = null
    }

    override fun close() {
        dropAhead()
        closeRange()
        spec = null
        // Only a transfer that started is ended: a failed open (no internet) would crash Media3 here.
        if (started) {
            started = false
            transferEnded()
        }
        uri = null
    }

    companion object {
        private val client: OkHttpClient = OkHttpClient.Builder().connectTimeout(10, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()
        private val pool = java.util.concurrent.Executors.newCachedThreadPool()

        /**
         * Opens the connection to a song's server ahead of time (one byte), so tapping the song
         * doesn't wait for a new connection: each song can live on a different server.
         */
        fun warm(url: String) {
            runCatching {
                client.newCall(Request.Builder().url(url).header("User-Agent", Streams.userAgentFor(url)).header("Range", "bytes=0-0").build()).execute().close()
            }
        }
    }
}
