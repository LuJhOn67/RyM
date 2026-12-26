package com.rymplayer.data

import android.content.Context
import com.rymplayer.playback.Streams
import com.rymplayer.tr
import java.io.File
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.MediaFormat
import org.schabi.newpipe.extractor.stream.DeliveryMethod
import org.schabi.newpipe.extractor.stream.Stream
import org.schabi.newpipe.extractor.stream.StreamInfo

/**
 * The picture a video download takes, at most [height] tall: [ready] files have their sound,
 * [split] ones need it joined (the second value) and are taken only when they're sharper.
 */
internal fun <T> pickVideo(ready: List<T>, split: List<T>, height: Int, heightOf: (T) -> Int): Pair<T, Boolean>? {
    val whole = ready.filter { heightOf(it) <= height }.maxByOrNull(heightOf)
    val apart = split.filter { heightOf(it) <= height }.maxByOrNull(heightOf)
    if (apart != null && (whole == null || heightOf(apart) > heightOf(whole))) return apart to true
    return (whole ?: ready.minByOrNull(heightOf))?.let { it to false }
}

/** "Title [id]", the title cut to fit: Android's file names end at 255 bytes, and a Japanese letter is 3 of them. */
internal fun linkName(title: String, id: String): String {
    var cut = title
    while (cut.toByteArray().size > 180 || cut.lastOrNull()?.isHighSurrogate() == true) cut = cut.dropLast(1)
    return Downloads.safeName("$cut [$id]")
}

/** Runs [work] in a folder of its own, removed when it ends, so two downloads at once never share a file. */
internal inline fun <T> inOwnFolder(root: File, work: (File) -> T): T {
    root.mkdirs()
    // What a closed app left half done.
    root.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > 24 * 3600_000L }?.forEach { it.deleteRecursively() }
    val dir = File.createTempFile("link", "", root).apply { delete(); mkdir() }
    try {
        return work(dir)
    } finally {
        dir.deleteRecursively()
    }
}

/** A link saved as a file, found with NewPipe: YouTube, SoundCloud, Bandcamp, PeerTube, media.ccc.de. */
object LinkDownload {
    /** Downloads into [dir] and returns the file, ready to be published. Blocking parts run where it's called. */
    suspend fun download(ctx: Context, link: String, video: Boolean, height: Int, dir: File): File {
        val url = link.trim()
        // SoundCloud sends songs in pieces, which our own client joins.
        if (SoundCloud.isLink(url)) {
            val track = SoundCloud.openLink(url).firstOrNull() ?: error("no song at this link")
            val file = SoundCloud.download(track.videoId, dir)
            // Under the song's name, not the service's number.
            val named = File(dir, "${linkName(track.title, track.videoId.removePrefix(SoundCloud.PREFIX))}.${file.extension}")
            check(file.renameTo(named)) { "could not name the file" }
            return named
        }
        Streams.initNewPipe()
        if (runCatching { NewPipe.getServiceByUrl(url) }.isFailure) {
            error(tr("RyM can't save from this site. It saves from YouTube, SoundCloud, Bandcamp, PeerTube and media.ccc.de"))
        }
        val info = StreamInfo.getInfo(url)
        val name = linkName(info.name, info.id)
        fun <S : Stream> usable(all: List<S>) = all.filter { it.isUrl && it.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP }
        fun saved(s: Stream, file: String): File = File(dir, file).also { Streams.save(s.content, Streams.userAgentFor(s.content), it) }
        // M4A first (every player takes it, and it's what joins into an MP4), then the highest rate.
        val sound = usable(info.audioStreams).maxWithOrNull(compareBy({ it.format == MediaFormat.M4A }, { it.averageBitrate }))
        if (!video && sound != null) return saved(sound, "$name.${sound.format?.suffix ?: "m4a"}")
        val joinable = usable(info.videoOnlyStreams).filter { it.format == MediaFormat.MPEG_4 && it.codec.orEmpty().startsWith("avc1") }
        val (picture, needsSound) = pickVideo(usable(info.videoStreams), if (sound?.format == MediaFormat.M4A) joinable else emptyList(), height) { it.height }
            ?: error("this link has no file RyM can save")
        if (!needsSound) return saved(picture, "$name.${picture.format?.suffix ?: "mp4"}")
        val parts = saved(picture, "picture.part") to saved(sound!!, "sound.part")
        val out = File(dir, "$name.mp4")
        remux(listOf(parts.first to "video/", parts.second to "audio/"), out)
        parts.first.delete()
        parts.second.delete()
        return out
    }

}
