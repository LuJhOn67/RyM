package com.rymplayer

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.await
import androidx.work.workDataOf
import com.rymplayer.data.Track
import java.util.UUID

/**
 * One song download as a job Android keeps running after RyM is swiped away, music playing or
 * not (it shows a "Downloading" notification while it runs).
 */
class DownloadWorker(ctx: Context, params: WorkerParameters) : CoroutineWorker(ctx, params) {
    override suspend fun doWork(): Result {
        val d = inputData
        val t = Track(
            videoId = d.getString("id") ?: return Result.failure(),
            title = d.getString("title").orEmpty(),
            artist = d.getString("artist").orEmpty(),
            album = d.getString("album").orEmpty(),
            duration = d.getString("duration").orEmpty(),
            thumb = d.getString("thumb"),
        )
        val prefs = applicationContext.getSharedPreferences("rym", Context.MODE_PRIVATE)
        return try {
            com.rymplayer.data.Downloads.save(applicationContext, t, com.rymplayer.data.SecureCookie.read(prefs), d.getBoolean("best", false))
            Result.success()
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Throwable) {
            android.util.Log.w("RyM", "download of ${t.videoId} failed", e)
            Result.failure(workDataOf(ERROR to (e.message ?: e.javaClass.simpleName)))
        }
    }

    // Android 10 and 11 run a fast job as a foreground service, which needs its notification.
    override suspend fun getForegroundInfo(): ForegroundInfo {
        val ctx = applicationContext
        val nm = ctx.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, tr("Downloads"), NotificationManager.IMPORTANCE_LOW))
        val n = NotificationCompat.Builder(ctx, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(tr("Downloading"))
            .setContentText(inputData.getString("title").orEmpty())
            .setOngoing(true)
            .build()
        return ForegroundInfo(id.hashCode(), n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }

    companion object {
        private const val CHANNEL = "downloads"
        const val ERROR = "error"

        /** Starts the download now; the id follows it (WorkManager's getWorkInfoByIdFlow). */
        suspend fun start(ctx: Context, t: Track, best: Boolean): UUID {
            val request = OneTimeWorkRequestBuilder<DownloadWorker>()
                .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
                .setInputData(workDataOf("id" to t.videoId, "title" to t.title, "artist" to t.artist, "album" to t.album, "duration" to t.duration, "thumb" to t.thumb, "best" to best))
                .build()
            // The same song twice runs once.
            // Awaited, so the job is stored before anyone looks it up by id.
            WorkManager.getInstance(ctx).enqueueUniqueWork("download-${t.videoId}", ExistingWorkPolicy.KEEP, request).await()
            return request.id
        }
    }
}

/**
 * "Download all" of the liked songs, one after another, as a job Android keeps running after RyM
 * is swiped away. The list waits in a file (too big for the job's own data).
 */
class DownloadAllWorker(ctx: Context, params: WorkerParameters) : CoroutineWorker(ctx, params) {
    override suspend fun doWork(): Result {
        val ctx = applicationContext
        val file = java.io.File(ctx.filesDir, LIST)
        val list = runCatching { org.json.JSONArray(file.readText()) }.getOrElse { return Result.failure() }
        val prefs = ctx.getSharedPreferences("rym", Context.MODE_PRIVATE)
        val best = inputData.getBoolean("best", false)
        val total = list.length()
        var saved = 0
        var skipped = 0
        var failed = 0
        fun counts(done: Int) = workDataOf(DONE to done, TOTAL to total, SAVED to saved, SKIPPED to skipped, FAILED to failed)
        runCatching { setForeground(notice(0, total)) }
        for (i in 0 until total) {
            val o = list.getJSONObject(i)
            val t = Track(
                videoId = o.getString("id"),
                title = o.optString("title"),
                artist = o.optString("artist"),
                album = o.optString("album"),
                duration = o.optString("duration"),
                thumb = o.optString("thumb").ifEmpty { null },
            )
            try {
                if (com.rymplayer.data.Downloads.save(ctx, t, com.rymplayer.data.SecureCookie.read(prefs), best) == "already saved") skipped++ else saved++
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Throwable) {
                android.util.Log.w("RyM", "download of ${t.videoId} failed", e)
                failed++
            }
            setProgress(counts(i + 1))
            runCatching { setForeground(notice(i + 1, total)) }
        }
        file.delete()
        return Result.success(counts(total))
    }

    private fun notice(done: Int, total: Int): ForegroundInfo {
        val ctx = applicationContext
        ctx.getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(CHANNEL, tr("Downloads"), NotificationManager.IMPORTANCE_LOW))
        val n = NotificationCompat.Builder(ctx, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(tr("Downloading"))
            .setContentText("$done / $total")
            .setProgress(total, done, false)
            .setOngoing(true)
            .build()
        return ForegroundInfo(NAME.hashCode(), n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }

    companion object {
        private const val CHANNEL = "downloads"
        private const val LIST = "download-all.json"
        const val NAME = "download-all"
        const val DONE = "done"
        const val TOTAL = "total"
        const val SAVED = "saved"
        const val SKIPPED = "skipped"
        const val FAILED = "failed"

        /** Starts downloading [songs] (unless a "Download all" is already running). */
        suspend fun start(ctx: Context, songs: List<Track>, best: Boolean) {
            val list = org.json.JSONArray()
            songs.forEach { t -> list.put(org.json.JSONObject().put("id", t.videoId).put("title", t.title).put("artist", t.artist).put("album", t.album).put("duration", t.duration).put("thumb", t.thumb ?: "")) }
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { java.io.File(ctx.filesDir, LIST).writeText(list.toString()) }
            val request = OneTimeWorkRequestBuilder<DownloadAllWorker>().setInputData(workDataOf("best" to best)).build()
            WorkManager.getInstance(ctx).enqueueUniqueWork(NAME, ExistingWorkPolicy.KEEP, request).await()
        }
    }
}
