package io.github.bttglc.omatodo

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class KeystoreSafeTest {
    @Test
    fun keyRoundTripsAndNeverLeavesPlain() {
        val context = Folders.context
        val secret = "AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ"
        val safe = KeystoreSafe(context)
        safe.forget()
        assertNull(safe.load())
        safe.save(secret)
        val file = context.filesDir.resolve("sync.key")
        assertTrue(file.exists())
        assertFalse("stored encrypted", String(file.readBytes(), Charsets.ISO_8859_1).contains("AGE-SECRET-KEY"))
        assertEquals(secret, KeystoreSafe(context).load())
        safe.forget()
        assertNull(KeystoreSafe(context).load())
    }
}
