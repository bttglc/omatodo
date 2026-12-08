package io.github.bttglc.omatodo

import org.junit.Assert.assertEquals
import org.junit.Test

/** Link extraction from to-do notes, matching desktop `src/links.rs`. */
class LinksTest {
    @Test
    fun findsUrlsWithoutTrailingPunctuation() {
        val text = "See https://example.com/a?b=1, and (http://x.org/y). Also <https://z.io>\nnot a link: http:/broken"
        assertEquals(listOf("https://example.com/a?b=1", "http://x.org/y", "https://z.io"), findLinks(text))
        assertEquals(emptyList<String>(), findLinks("no links here"))
    }

    @Test
    fun keepsBalancedParenthesesAndDeduplicates() {
        val wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)"
        assertEquals(listOf(wiki), findLinks("wiki $wiki and again ($wiki)."))
    }

    @Test
    fun linkLabelStripsSchemeAndTrailingSlash() {
        assertEquals("example.com", linkLabel("https://example.com/"))
        assertEquals("x.org/y", linkLabel("http://x.org/y"))
    }
}
