package com.rymplayer.data

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import java.io.File
import com.rymplayer.playback.Streams
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Songs saved to the phone's Music/RymPlayer folder. They show in Library > Downloads and play
 * from the file afterwards, also without internet.
 */
object Downloads {
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("downloads", Context.MODE_PRIVATE)

    /** The folder picked for downloads (an SD card's too), while RyM may still write there; null:
     *  Music/RymPlayer (backlog 53). */
    fun folder(ctx: Context): Uri? {
        val u = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE).getString("download_tree", null)?.let(Uri::parse) ?: return null
        return u.takeIf { ctx.contentResolver.persistedUriPermissions.any { it.uri == u && it.isWritePermission } }
    }

    /** Where downloads go, as shown in the settings. */
    fun folderName(ctx: Context): String = folder(ctx)?.let { u ->
        val id = runCatching { android.provider.DocumentsContract.getTreeDocumentId(u) }.getOrNull().orEmpty()
        val (volume, path) = id.substringBefore(':') to id.substringAfter(':', "")
        (if (volume == "primary") "" else "SD ($volume): ") + path.ifEmpty { "/" }
    } ?: "Music/RymPlayer"

    /** Downloads go to [tree] (picked with the system's folder window), or back to Music with null. */
    fun useFolder(ctx: Context, tree: Uri?) {
        val prefs = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE)
        prefs.getString("download_tree", null)?.let(Uri::parse)?.takeIf { it != tree }?.let { old ->
            runCatching { ctx.contentResolver.releasePersistableUriPermission(old, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
        }
        if (tree != null) {
            ctx.contentResolver.takePersistableUriPermission(tree, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            prefs.edit().putString("download_tree", tree.toString()).apply()
        } else prefs.edit().remove("download_tree").apply()
    }

    /**
     * Saved songs, newest first. Files the user deleted are left out. Off the main thread: each
     * file is checked by opening it, a call to Android that's slow on some phones (a Xiaomi froze
     * past 5 seconds with many songs, and Android closed RyM).
     */
    suspend fun list(ctx: Context): List<Track> = withContext(Dispatchers.IO) {
        prefs(ctx).all.mapNotNull { (id, v) ->
            val j = runCatching { Json.parseToJsonElement(v as String) }.getOrNull() ?: return@mapNotNull null
            val at = j.at("at")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content?.toLongOrNull() } ?: 0L
            at to Track(id, j.at("title").str.orEmpty(), j.at("artist").str.orEmpty(), j.at("album").str.orEmpty(), j.at("duration").str.orEmpty(), j.at("thumb").str)
        }.sortedByDescending { it.first }.map { it.second }.filter { uriFor(ctx, it.videoId) != null }
    }

    /** Files found there lately (song id -> file, when): not opened again for 10 minutes. */
    private val seen = java.util.concurrent.ConcurrentHashMap<String, Pair<Uri, Long>>()
    private const val SEEN_FOR_MS = 10 * 60 * 1000L

    /**
     * The saved file for a song, if it's still there. A song never saved answers at once; a saved
     * one is opened to see it's there (a call to Android: callers keep it off the main thread).
     */
    fun uriFor(ctx: Context, videoId: String): Uri? {
        val raw = prefs(ctx).getString(videoId, null) ?: return null
        val uri = runCatching { Json.parseToJsonElement(raw).at("uri").str }.getOrNull()?.let(Uri::parse) ?: return null
        val now = System.currentTimeMillis()
        seen[videoId]?.let { (u, at) -> if (u == uri && now - at < SEEN_FOR_MS) return uri }
        val exists = runCatching { ctx.contentResolver.openFileDescriptor(uri, "r")?.close() != null }.getOrDefault(false)
        if (exists) seen[videoId] = uri to now else {
            seen.remove(videoId)
            prefs(ctx).edit().remove(videoId).apply()
        }
        return uri.takeIf { exists }
    }

    /** [uriFor] off the main thread, for the player. */
    suspend fun uriForAsync(ctx: Context, videoId: String): Uri? = withContext(Dispatchers.IO) { uriFor(ctx, videoId) }

    /** Downloads a song into Music/RymPlayer; returns the file name. */
    /**
     * Puts a downloaded file where the phone's apps see it: videos in Movies/RymPlayer, sound in
     * Music/RymPlayer. Returns where it went.
     */
    fun publish(ctx: Context, file: java.io.File, video: Boolean): String {
        val resolver = ctx.contentResolver
        val ext = file.extension.lowercase()
        val mime = when {
            video && ext == "webm" -> "video/webm"
            video -> "video/mp4"
            ext == "webm" -> "audio/webm"
            ext == "m4a" || ext == "mp4" -> "audio/mp4"
            ext == "mp3" -> "audio/mpeg"
            ext == "opus" || ext == "ogg" -> "audio/ogg"
            else -> "application/octet-stream"
        }
        val folder = if (video) Environment.DIRECTORY_MOVIES + "/RymPlayer" else Environment.DIRECTORY_MUSIC + "/RymPlayer"
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, folder)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val collection = if (video) MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        else MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        val item = resolver.insert(collection, values) ?: error("can't create the file in $folder")
        resolver.openOutputStream(item)!!.use { out -> file.inputStream().use { it.copyTo(out) } }
        resolver.update(item, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        file.delete()
        return folder
    }

    /** One save per song at a time: a tap while "Download all" reaches the same song waits, then finds it saved. */
    private val saving = java.util.concurrent.ConcurrentHashMap<String, kotlinx.coroutines.sync.Mutex>()

    suspend fun save(ctx: Context, t: Track, cookie: String?, best: Boolean): String = saving.computeIfAbsent(t.videoId) { kotlinx.coroutines.sync.Mutex() }.withLock { saveNow(ctx, t, cookie, best) }

    private suspend fun saveNow(ctx: Context, t: Track, cookie: String?, best: Boolean): String = withContext(Dispatchers.IO) {
        uriFor(ctx, t.videoId)?.let { return@withContext "already saved" }
        // A song heard before is copied from the song cache (no internet). Best: YouTube Music's
        // own player with the account (256 kbps for Premium), then yt-dlp (slow on a phone); if
        // both fail, or in fast mode, the file playback uses (about 160 kbps, in seconds).
        // Signed out, yt-dlp gets the same 160 kbps as the fast way, only slower.
        val best = best && !cookie.isNullOrBlank()
        val tmp = File(ctx.cacheDir, "saving").apply { mkdirs() }
        val audio = runCatching { com.rymplayer.playback.SongCache.saveTo(ctx, t.videoId, tmp, best) }.getOrNull()
            ?: if (best && isYouTube(t.videoId)) {
                runCatching { Streams.bestFile(t.videoId, tmp) }
                    .onFailure { android.util.Log.w("RyM", "YouTube Music's player gave no file for ${t.videoId}, trying yt-dlp", it) }
                    .recoverCatching { YtDlp.download(ctx, t.videoId, cookie) }
                    .onFailure { android.util.Log.w("RyM", "yt-dlp download of ${t.videoId} failed, using the player's file", it) }
                    .getOrElse { Streams.audioFile(ctx, t.videoId) }
            } else {
                Streams.audioFile(ctx, t.videoId)
            }
        try {
            val mp4 = audio.extension == "m4a"
            val base = safeName("${t.artist} - ${t.title}")
            // Some phones refuse ".webm" in Music (they take it for video); Matroska is the same container.
            val kinds = if (mp4) listOf("m4a" to "audio/mp4") else listOf("webm" to "audio/webm", "mka" to "audio/x-matroska")
            val resolver = ctx.contentResolver
            var name = ""
            var refused: Exception? = null
            // A folder picked in the settings (an SD card's too): the file goes there.
            folder(ctx)?.let { tree ->
                val parent = android.provider.DocumentsContract.buildDocumentUriUsingTree(tree, android.provider.DocumentsContract.getTreeDocumentId(tree))
                val (ext, mime) = kinds.first()
                name = "$base.$ext"
                val doc = android.provider.DocumentsContract.createDocument(resolver, parent, mime, name) ?: error("can't create the file in ${folderName(ctx)}")
                try {
                    resolver.openOutputStream(doc)!!.use { out -> audio.inputStream().use { it.copyTo(out) } }
                } catch (e: Exception) {
                    runCatching { android.provider.DocumentsContract.deleteDocument(resolver, doc) }
                    throw e
                }
                remember(ctx, t, doc)
                return@withContext name
            }
            val item = kinds.firstNotNullOfOrNull { (ext, mime) ->
                name = "$base.$ext"
                val values = ContentValues().apply {
                    put(MediaStore.Audio.Media.DISPLAY_NAME, name)
                    put(MediaStore.Audio.Media.MIME_TYPE, mime)
                    put(MediaStore.Audio.Media.RELATIVE_PATH, Environment.DIRECTORY_MUSIC + "/RymPlayer")
                    put(MediaStore.Audio.Media.TITLE, t.title)
                    put(MediaStore.Audio.Media.ARTIST, t.artist)
                    put(MediaStore.Audio.Media.IS_PENDING, 1)
                }
                runCatching { resolver.insert(MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values) }
                    .onFailure { refused = it as? Exception; android.util.Log.w("RyM", "Music folder refused $name", it) }
                    .getOrNull()
            } ?: error("can't create the file in Music${refused?.message?.let { ": $it" } ?: ""}")
            try {
                resolver.openOutputStream(item)!!.use { out -> audio.inputStream().use { it.copyTo(out) } }
                resolver.update(item, ContentValues().apply { put(MediaStore.Audio.Media.IS_PENDING, 0) }, null, null)
            } catch (e: Exception) {
                resolver.delete(item, null, null)
                throw e
            }
            remember(ctx, t, item)
            name
        } finally {
            if (audio.parentFile == tmp) audio.delete()
        }
    }

    /** The saved file of [t], for the Downloads list and playing it from there. */
    private fun remember(ctx: Context, t: Track, item: Uri) {
        val meta = buildJsonObject {
            put("uri", item.toString())
            put("title", t.title)
            put("artist", t.artist)
            put("album", t.album)
            put("duration", t.duration)
            t.thumb?.let { put("thumb", it) }
            put("at", System.currentTimeMillis())
        }
        prefs(ctx).edit().putString(t.videoId, meta.toString()).apply()
    }

    /** Characters file systems refuse become `_`. */
    fun safeName(s: String): String = s.map { if (it in "<>:\"/\\|?*" || it.isISOControl()) '_' else it }.joinToString("").trim().trimEnd('.')
}
