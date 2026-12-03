package io.github.bttglc.omatodo

import android.annotation.SuppressLint
import android.content.Context
import android.provider.Settings
import java.security.MessageDigest
import java.time.ZoneId
import uniffi.omatodo_ffi.FolderEntry
import uniffi.omatodo_ffi.FolderStorage
import uniffi.omatodo_ffi.KeySafe
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.StorageException

/** The phone's clock as the core takes it: Unix milliseconds and the local offset from UTC. */
fun moment(ms: Long = System.currentTimeMillis()): Moment {
    val offset = ZoneId.systemDefault().rules.getOffset(java.time.Instant.ofEpochMilli(ms))
    return Moment(ms, offset.totalSeconds / 60)
}

/** No folder picked yet: nothing in it, nothing can be written. */
object NoFolder : FolderStorage {
    override fun list(dir: String): List<FolderEntry> = emptyList()
    override fun read(path: String): ByteArray = throw StorageException.NotFound()
    override fun write(path: String, bytes: ByteArray) = throw StorageException.Failed("No sync folder picked")
    override fun makeDir(dir: String) = throw StorageException.Failed("No sync folder picked")
    override fun remove(path: String) {}
    override fun removeDir(dir: String) {}
    override fun isDir(path: String): Boolean = false
}

/** Held in memory only (until the key store keeps it). */
class MemoryKeySafe : KeySafe {
    @Volatile private var secret: String? = null
    override fun load(): String? = secret
    override fun save(secret: String) { this.secret = secret }
    override fun forget() { secret = null }
}

/** The sync folder the core reaches: none until one is picked, then that one (kept across starts). */
class SwitchableFolder(@Volatile var target: FolderStorage = NoFolder) : FolderStorage {
    override fun list(dir: String) = target.list(dir)
    override fun read(path: String) = target.read(path)
    override fun write(path: String, bytes: ByteArray) = target.write(path, bytes)
    override fun makeDir(dir: String) = target.makeDir(dir)
    override fun remove(path: String) = target.remove(path)
    override fun removeDir(dir: String) = target.removeDir(dir)
    override fun isDir(path: String) = target.isDir(path)
}

/** What the phone remembers outside the database: the picked folder, and that setup was done. */
object Prefs {
    private fun of(context: Context) = context.getSharedPreferences("omatodo", Context.MODE_PRIVATE)

    fun folder(context: Context): android.net.Uri? = of(context).getString("folder", null)?.let(android.net.Uri::parse)

    fun setFolder(context: Context, tree: android.net.Uri?) = of(context).edit().putString("folder", tree?.toString()).apply()

    fun setUp(context: Context): Boolean = of(context).getBoolean("set_up", false)

    fun markSetUp(context: Context) = of(context).edit().putBoolean("set_up", true).apply()
}

object Core {
    @Volatile private var opened: Omatodo? = null
    val folder = SwitchableFolder()

    /** The core over this phone's database (one per process). */
    fun get(context: Context): Omatodo = opened ?: synchronized(this) {
        opened ?: open(context.applicationContext).also { opened = it }
    }

    /** The core, or why the database can't be opened (damaged). */
    fun attempt(context: Context): Result<Omatodo> = runCatching { get(context) }

    /** omatodo's database on this phone. */
    fun dbFile(context: Context): java.io.File = context.filesDir.resolve("omatodo.db")

    /** Uses `tree` as the sync folder from now on (or none). */
    fun useFolder(context: Context, tree: android.net.Uri?) {
        folder.target = tree?.let { DocumentFolder(context.applicationContext, it) } ?: NoFolder
        Prefs.setFolder(context, tree)
    }

    private fun open(context: Context): Omatodo {
        Prefs.folder(context)?.let { tree ->
            val held = context.contentResolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission && it.isWritePermission }
            if (held && DocumentFolder.accepts(tree)) folder.target = DocumentFolder(context, tree)
        }
        val db = dbFile(context).absolutePath
        return Omatodo.open(db, context.filesDir.absolutePath, fingerprint(context, db), folder, KeystoreSafe(context))
    }

    /** This phone and this database: a database restored onto another phone is noticed. */
    @SuppressLint("HardwareIds")
    private fun fingerprint(context: Context, db: String): String {
        val id = Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID) ?: "unknown"
        val digest = MessageDigest.getInstance("SHA-256").digest("$id|$db".toByteArray())
        return digest.joinToString("") { "%02x".format(it) }
    }
}
