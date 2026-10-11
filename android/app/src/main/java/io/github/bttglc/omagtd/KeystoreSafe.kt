package io.github.bttglc.omagtd

import android.content.Context
import uniffi.omagtd_ffi.KeySafe

/** This phone's folder key, encrypted with a key the system key store holds (not written yet). */
class KeystoreSafe(context: Context) : KeySafe {
    override fun load(): String? = TODO()
    override fun save(secret: String): Unit = TODO()
    override fun forget(): Unit = TODO()
}
