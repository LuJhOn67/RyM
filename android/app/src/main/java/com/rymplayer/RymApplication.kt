package com.rymplayer

class RymApplication : android.app.Application() {
    override fun onCreate() {
        super.onCreate()
        com.rymplayer.playback.CachePreference.installImageLoader(this)
    }
}
