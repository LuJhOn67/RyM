package com.rymplayer.data

import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ArtistHeaderTest {
    @Test
    fun readsTheNameTheBiggestPhotoAndTheFollowers() {
        val page = Json.parseToJsonElement(
            """{"header":{"musicImmersiveHeaderRenderer":{
                "title":{"runs":[{"text":"FLAVOR FOLEY"}]},
                "thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[{"url":"small"},{"url":"big"}]}}},
                "subscriptionButton":{"subscribeButtonRenderer":{"subscriberCountText":{"runs":[{"text":"527K"}]}}}
            }}}""",
        )
        assertEquals(ArtistHeader("FLAVOR FOLEY", "big", "527K"), artistHeader(page))
    }

    @Test
    fun aPageWithoutAHeaderGivesNothing() {
        assertNull(artistHeader(Json.parseToJsonElement("""{"contents":{}}""")))
    }
}
