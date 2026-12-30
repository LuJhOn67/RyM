package com.rymplayer.playback

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CachePreferenceTest {
    @Test fun mobileWarningOnlyWhenCacheIsOffAndNotAlreadyShown() {
        assertTrue(CachePreference.warnMobile(enabled = false, mobile = true, alreadyWarned = false))
        assertFalse(CachePreference.warnMobile(enabled = true, mobile = true, alreadyWarned = false))
        assertFalse(CachePreference.warnMobile(enabled = false, mobile = false, alreadyWarned = false))
        assertFalse(CachePreference.warnMobile(enabled = false, mobile = true, alreadyWarned = true))
    }
}
