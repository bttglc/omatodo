package io.github.bttglc.omatodo

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Quick-insert sigil rules: smart spacing, switching/toggling bare markers, and smart quotes. */
class SigilInsertTest {
    private fun at(text: String, cursor: Int = text.length) = TextFieldValue(text, TextRange(cursor))

    @Test
    fun insertsMarkerAtStartOrWithSpace() {
        assertEquals(at("+", 1), insertSigil(at(""), '+'))
        assertEquals(at("Call mom #", 10), insertSigil(at("Call mom"), '#'))
        assertEquals(at("Call mom %", 10), insertSigil(at("Call mom "), '%'))
        assertEquals(at("Call +Gar #", 11), insertSigil(at("Call +Gar"), '#'))
    }

    @Test
    fun switchesOrTogglesBareMarkerInPlace() {
        assertEquals(at("Call mom #", 10), insertSigil(at("Call mom +"), '#'))
        assertEquals(at("#", 1), insertSigil(at("+"), '#'))
        assertEquals(at("", 0), insertSigil(at("+"), '+'))
        assertEquals(at("Call mom ", 9), insertSigil(at("Call mom #"), '#'))
        assertEquals(at("Call tomorrow", 5), insertSigil(at("Call + tomorrow", 6), '+'))
        assertEquals(at("Call # tomorrow", 6), insertSigil(at("Call + tomorrow", 6), '#'))
    }

    @Test
    fun prefixesExistingWordAtCursor() {
        assertEquals(at("Buy +Kitchen", 5), insertSigil(at("Buy Kitchen", 4), '+'))
        assertEquals(at("Buy + paint", 5), insertSigil(at("Buy paint", 3), '+'))
    }

    @Test
    fun replacesSelectionWithMarker() {
        val selected = TextFieldValue("Buy old", TextRange(4, 7))
        assertEquals(at("Buy +", 5), insertSigil(selected, '+'))
    }

    @Test
    fun smartQuotesOpenCloseAndWrapSelection() {
        assertEquals(at("\"", 1), insertSigil(at(""), '"'))
        assertEquals(at("Read \"", 6), insertSigil(at("Read"), '"'))
        assertEquals(at("Read \"", 6), insertSigil(at("Read "), '"'))
        assertEquals(at("Read \"Tomorrow\"", 15), insertSigil(at("Read \"Tomorrow"), '"'))
        assertEquals(at("Read \"A\" \"", 10), insertSigil(at("Read \"A\""), '"'))
        assertEquals(at("Read \"Tomorrow", 6), insertSigil(at("Read Tomorrow", 5), '"'))

        val selected = TextFieldValue("Read Tomorrow now", TextRange(5, 13))
        assertEquals(at("Read \"Tomorrow\" now", 15), insertSigil(selected, '"'))
    }

    @Test
    fun activeBareSigilTracksBareMarkersAtCursor() {
        assertEquals('+', activeBareSigil(at("+")))
        assertEquals('#', activeBareSigil(at("Call #")))
        assertEquals('%', activeBareSigil(at("Call % tomorrow", 6)))
        assertNull(activeBareSigil(at("")))
        assertNull(activeBareSigil(at("Call +Gar")))
        assertNull(activeBareSigil(at("Buy +Kitchen", 5)))
        assertNull(activeBareSigil(TextFieldValue("+", TextRange(0, 1))))
    }
}
