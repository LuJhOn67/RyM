package com.rymplayer

import org.junit.Assert.assertEquals
import org.junit.Test

class ArabicCountTest {
    private val songs = AR_FORMS.getValue("songs")

    @Test
    fun countsTakeTheRightForm() {
        assertEquals("أغنية", arabicCount(1, songs))
        assertEquals("أغنيتان", arabicCount(2, songs))
        assertEquals("3 أغانٍ", arabicCount(3, songs))
        assertEquals("10 أغانٍ", arabicCount(10, songs))
        assertEquals("15 أغنية", arabicCount(15, songs))
        assertEquals("103 أغانٍ", arabicCount(103, songs))
        assertEquals("100 أغنية", arabicCount(100, songs))
        assertEquals("0 أغنية", arabicCount(0, songs))
        assertEquals("12 فناناً", arabicCount(12, AR_FORMS.getValue("artists")))
        assertEquals("200 فنان", arabicCount(200, AR_FORMS.getValue("artists")))
    }

    @Test
    fun numbersStayWestern() {
        java.util.Locale.setDefault(java.util.Locale.forLanguageTag("ar-EG"))
        try {
            assertEquals("3:05", fmt("%d:%02d", 3, 5))
            assertEquals("1.25", fmt("%.2f", 1.25))
        } finally {
            java.util.Locale.setDefault(java.util.Locale.US)
        }
    }
}
