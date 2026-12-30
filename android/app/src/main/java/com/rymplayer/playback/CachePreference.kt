package com.rymplayer.playback

import android.content.Context

/** Preference for retaining streamed songs and covers; existing user files are never deleted. */
object CachePreference {
    private const val FILE = "rym_cache_preference"
    private const val ENABLED = "enabled"

    fun enabled(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).getBoolean(ENABLED, false)

    fun setEnabled(context: Context, enabled: Boolean) {
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().putBoolean(ENABLED, enabled).apply()
        if (!enabled) SongCache.stopFilling()
        installImageLoader(context)
    }

    fun installImageLoader(context: Context) {
        val app = context.applicationContext
        val policy = if (enabled(app)) coil.request.CachePolicy.ENABLED else coil.request.CachePolicy.DISABLED
        coil.Coil.setImageLoader(coil.ImageLoader.Builder(app).diskCachePolicy(policy).build())
    }

    internal fun warnMobile(enabled: Boolean, mobile: Boolean, alreadyWarned: Boolean): Boolean =
        !enabled && mobile && !alreadyWarned
}
