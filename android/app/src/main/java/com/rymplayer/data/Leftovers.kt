package com.rymplayer.data

import java.io.File

/**
 * What the Python tools (yt-dlp, ytmusicapi) left on a phone that had an earlier RyM: their
 * unpacked files, and the copy of the sign-in cookie yt-dlp was given. Gone on the next start.
 */
internal fun removePythonLeftovers(files: File, noBackup: File, cache: File) {
    listOf(
        File(noBackup, "youtubedl-android"), File(files, "ytmusicapi"), File(files, "ytm_bridge.py"), File(files, "cookies-ytdlp.txt"),
        File(cache, "ytdlp"), File(cache, "ytdlp-any"), File(cache, "ytm_bridge.log"),
    ).forEach { it.deleteRecursively() }
}
