package com.rymplayer.playback

import android.content.Context
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.cache.ContentMetadata
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import java.io.File

/**
 * Songs heard online are kept as they stream, so they play again without internet.
 * Kept per song and format ("<id>/<itag>"): YouTube's links change, the song's bytes don't.
 */
object SongCache {
    // shortcut: a fixed 1 GB (oldest heard goes first), a setting if people ask for more.
    private const val LIMIT = 1L shl 30
    private const val OFFLINE = "https://cache.rym/"

    fun stopFilling() { writing?.cancel() }

    @Volatile private var cache: SimpleCache? = null

    fun get(ctx: Context): SimpleCache = cache ?: synchronized(this) {
        cache ?: SimpleCache(File(ctx.cacheDir, "songs"), LeastRecentlyUsedCacheEvictor(LIMIT), StandaloneDatabaseProvider(ctx.applicationContext)).also { cache = it }
    }

    /** The cache key for a song played from [url]: YouTube's audio only (its links expire). */
    fun keyFor(videoId: String, url: String): String? {
        if (url.startsWith(OFFLINE)) return url.removePrefix(OFFLINE)
        val u = runCatching { java.net.URI(url) }.getOrNull() ?: return null
        if (!u.host.orEmpty().endsWith("googlevideo.com")) return null
        val itag = u.rawQuery.orEmpty().split('&').firstNotNullOfOrNull { kv -> kv.split('=', limit = 2).takeIf { it[0] == "itag" }?.getOrNull(1) }
        return itag?.takeIf { it.isNotEmpty() }?.let { "$videoId/$it" }
    }

    /** A link that plays the song whole from the cache, without internet; null if it isn't all there. */
    fun offlineUrl(ctx: Context, videoId: String): String? {
        val c = get(ctx)
        val key = c.keys.firstOrNull { it.startsWith("$videoId/") && whole(c, it) } ?: return null
        return OFFLINE + key
    }

    /** Fetches the rest of a song as it plays, so one heard even in part plays offline later. */
    fun fill(ctx: Context, key: String, url: String) {
        if (!CachePreference.enabled(ctx)) return
        val c = get(ctx)
        if (whole(c, key)) return
        val source = androidx.media3.datasource.cache.CacheDataSource(c, WebDataSource.Factory().createDataSource())
        val spec = androidx.media3.datasource.DataSpec.Builder().setUri(url).setKey(key).build()
        // One song at a time: skipping on stops the last one's fetch (what it got is kept, and goes on next time).
        val w = androidx.media3.datasource.cache.CacheWriter(source, spec, null, null)
        writing?.cancel()
        writing = w
        if (!CachePreference.enabled(ctx)) { w.cancel(); return }
        runCatching { w.cache() }
            .onFailure { if (it !is java.io.InterruptedIOException) android.util.Log.w("RyM", "song cache: $key not kept (${it.message})") }
    }

    /**
     * Writes a song kept whole here into [dir] (no internet needed); null if it isn't all there,
     * or, with [best], if it isn't the 256 kbps stream.
     */
    fun saveTo(ctx: Context, videoId: String, dir: File, best: Boolean): File? {
        val c = get(ctx)
        val key = c.keys.firstOrNull { it.startsWith("$videoId/") && whole(c, it) && (!best || it.endsWith("/774")) } ?: return null
        val out = File(dir, "$videoId.${if (key.substringAfter('/') in setOf("139", "140", "141")) "m4a" else "webm"}")
        val src = androidx.media3.datasource.cache.CacheDataSource(c, null)
        try {
            src.open(androidx.media3.datasource.DataSpec.Builder().setUri(OFFLINE + key).setKey(key).build())
            out.outputStream().use { o ->
                val buf = ByteArray(1 shl 16)
                while (true) {
                    val n = src.read(buf, 0, buf.size)
                    if (n == androidx.media3.common.C.RESULT_END_OF_INPUT) break
                    o.write(buf, 0, n)
                }
            }
        } catch (e: Exception) {
            out.delete()
            throw e
        } finally {
            src.close()
        }
        return out
    }

    @Volatile private var writing: androidx.media3.datasource.cache.CacheWriter? = null

    private fun whole(c: SimpleCache, key: String): Boolean {
        val len = ContentMetadata.getContentLength(c.getContentMetadata(key))
        return len > 0 && c.isCached(key, 0, len)
    }
}
