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
