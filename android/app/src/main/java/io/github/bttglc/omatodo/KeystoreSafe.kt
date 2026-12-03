package io.github.bttglc.omatodo

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.io.File
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.omatodo_ffi.KeySafe
import uniffi.omatodo_ffi.StorageException

/**
 * This phone's folder key, encrypted with an AES key the system key store holds (in the phone's
 * secure chip where it has one) and never lets out. Only the encrypted form is on disk.
 */
class KeystoreSafe(context: Context) : KeySafe {
    private val file = File(context.filesDir, "sync.key")

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        fun make(strongBox: Boolean): SecretKey {
            val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .apply { if (strongBox && Build.VERSION.SDK_INT >= 28) setIsStrongBoxBacked(true) }
                .build()
            return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER).apply { init(spec) }.generateKey()
        }
        return try {
            make(strongBox = true)
        } catch (_: StrongBoxUnavailableException) {
            make(strongBox = false)
        } catch (_: ProviderException) {
            make(strongBox = false)
        }
    }

    override fun load(): String? = try {
        if (!file.exists()) {
            null
        } else {
            val bytes = file.readBytes()
            if (bytes.size <= IV) {
                null
            } else {
                val cipher = Cipher.getInstance(TRANSFORMATION)
                cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, IV))
                String(cipher.doFinal(bytes, IV, bytes.size - IV), Charsets.UTF_8)
            }
        }
    } catch (_: Exception) {
        null
    }

    override fun save(secret: String) {
        val temp = File(file.parentFile, ".tmp-sync.key-${System.nanoTime()}")
        try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            val iv = cipher.iv
            if (iv == null || iv.size != IV) throw StorageException.Failed("Unexpected key cipher IV")
            val sealed = iv + cipher.doFinal(secret.toByteArray(Charsets.UTF_8))
            temp.outputStream().use { out ->
                out.write(sealed)
                out.flush()
                out.fd.sync()
            }
            if (!temp.renameTo(file)) throw StorageException.Failed("Could not keep the sync key")
        } catch (e: StorageException) {
            temp.delete()
            throw e
        } catch (e: Exception) {
            temp.delete()
            throw StorageException.Failed(e.message ?: "Could not keep the sync key")
        }
    }

    override fun forget() {
        if (file.exists() && !file.delete()) {
            throw StorageException.Failed("Could not remove the sync key")
        }
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val ALIAS = "omatodo-folder-key"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV = 12
    }
}
