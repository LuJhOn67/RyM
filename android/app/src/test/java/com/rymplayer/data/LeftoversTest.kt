package com.rymplayer.data

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The first start after Python was taken out: its files go (the cookie copy too), nothing else does. */
class LeftoversTest {
    @Test
    fun onlyPythonsFilesGo() {
        val root = Files.createTempDirectory("leftovers").toFile()
        val files = File(root, "files")
        val noBackup = File(root, "no_backup")
        val cache = File(root, "cache")
        fun made(dir: File, path: String) = File(dir, path).apply { parentFile!!.mkdirs(); writeText("x") }
        val gone = listOf(
            made(noBackup, "youtubedl-android/packages/python/usr/bin/python"), made(files, "ytmusicapi/ytmusicapi/__init__.py"),
            made(files, "ytm_bridge.py"), made(files, "cookies-ytdlp.txt"), made(cache, "ytdlp/a.webm"), made(cache, "ytdlp-any/a.mp4"), made(cache, "ytm_bridge.log"),
        )
        val kept = listOf(made(noBackup, "other"), made(files, "downloads.json"), made(cache, "audio/a.webm"))
        removePythonLeftovers(files, noBackup, cache)
        gone.forEach { assertFalse(it.path, it.exists()) }
        kept.forEach { assertTrue(it.path, it.exists()) }
        root.deleteRecursively()
    }
}
