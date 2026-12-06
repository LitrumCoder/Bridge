package io.bridge.app

import io.bridge.app.service.SafNamePolicy
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class SafAndShareUtilsTest {
    @Test
    fun sanitizesUnsafeSegmentsAndHandlesConflicts() {
        assertEquals("my_file.txt", SafNamePolicy.sanitizeSegment("my:file.txt"))
        assertEquals("file", SafNamePolicy.sanitizeSegment(".."))

        val existing = setOf("photo.jpg", "photo (1).jpg")
        assertEquals("photo (2).jpg", SafNamePolicy.uniqueName("photo.jpg", existing))
        assertEquals("readme", SafNamePolicy.uniqueName("readme", setOf("other")))
    }

    @Test
    fun preservesRelativeSubdirectories() {
        val root = File("/data/incoming")
        val target = File("/data/incoming/Album/2026/shot.png")
        assertEquals(listOf("Album", "2026", "shot.png"), SafNamePolicy.relativeSegments(root, target))
    }
}
