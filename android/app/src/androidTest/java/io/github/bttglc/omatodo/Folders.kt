package io.github.bttglc.omatodo

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.Until
import java.util.regex.Pattern

/** Test helpers: a fresh folder in the phone's shared storage, granted through the real picker. */
object Folders {
    val context: Context get() = InstrumentationRegistry.getInstrumentation().targetContext
    val device: UiDevice get() = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())

    fun shell(command: String): String = device.executeShellCommand(command)

    /** `/sdcard/<path>` (emptied unless `fresh` is false), granted to the app as its sync folder. */
    fun grant(path: String, fresh: Boolean = true): Uri {
        shell("cmd statusbar collapse")
        if (fresh) shell("rm -rf /sdcard/$path")
        shell("mkdir -p /sdcard/$path")
        context.getSharedPreferences("tests", Context.MODE_PRIVATE).edit().remove("tree").commit()
        val intent = Intent().setClassName(context, "io.github.bttglc.omatodo.GrantFolderActivity")
            .putExtra("path", path).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
        val use = device.wait(Until.findObject(By.text(Pattern.compile("(?i)use this folder"))), 15_000)
            ?: error("The folder picker didn't offer \"Use this folder\"")
        use.click()
        device.wait(Until.findObject(By.text(Pattern.compile("(?i)allow"))), 10_000)?.click()
        repeat(50) {
            context.getSharedPreferences("tests", Context.MODE_PRIVATE).getString("tree", null)?.let { return Uri.parse(it) }
            Thread.sleep(200)
        }
        error("No folder was granted")
    }

    fun release(tree: Uri) {
        context.contentResolver.releasePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
    }
}
