package io.github.bttglc.omatodo

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** Every screen takes its text sizes from `Look.kt`, so the sizes can't drift apart again. */
class SizesTest {
    @Test
    fun onlyTheLookSetsTextSizes() {
        val screens = File("src/main/java/io/github/bttglc/omatodo").listFiles { f -> f.extension == "kt" && f.name != "Look.kt" }!!
        val sizes = Regex("""\b\d+(\.\d+)?\.sp\b""")
        val found = screens.sortedBy { it.name }.flatMap { file ->
            file.readLines().mapIndexedNotNull { i, line -> if (sizes.containsMatchIn(line)) "${file.name}:${i + 1}: ${line.trim()}" else null }
        }
        assertEquals("text sizes set outside Look.kt:\n" + found.joinToString("\n"), emptyList<String>(), found)
    }
}
