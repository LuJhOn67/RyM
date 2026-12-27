package com.rymplayer.data

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SongDetailsTest {
    @Test
    fun readsViewsDateAndDescription() {
        val player = Json.parseToJsonElement(
            """{"videoDetails":{"viewCount":"152420937","shortDescription":"Provided to YouTube"},
                "microformat":{"microformatDataRenderer":{"publishDate":"2017-11-28T08:03:25-08:00"}}}""",
        )
        assertEquals(SongDetails(152420937, "2017-11-28", "Provided to YouTube"), songDetails(player))
    }

    @Test
    fun anAnswerWithoutAnyOfThemGivesNothing() {
        assertNull(songDetails(Json.parseToJsonElement("""{"playabilityStatus":{"status":"ERROR"}}""")))
    }
}
