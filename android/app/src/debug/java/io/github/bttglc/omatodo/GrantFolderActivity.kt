package io.github.bttglc.omatodo

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.DocumentsContract

/** Debug builds only: opens the system folder picker at `extra("path")` and keeps the grant. */
class GrantFolderActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val path = intent.getStringExtra("path") ?: "Sync"
        val start = DocumentsContract.buildDocumentUri(DocumentFolder.PHONE_STORAGE, "primary:$path")
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(DocumentsContract.EXTRA_INITIAL_URI, start)
        startActivityForResult(pick, 1)
    }

    @Deprecated("A one-off for tests")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        data?.data?.let { tree ->
            contentResolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            getSharedPreferences("tests", MODE_PRIVATE).edit().putString("tree", tree.toString()).commit()
        }
        finish()
    }
}
