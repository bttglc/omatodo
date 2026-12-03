package io.github.bttglc.omatodo

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.view.WindowManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.DeviceRow
import uniffi.omatodo_ffi.JoinAnswer
import uniffi.omatodo_ffi.JoinOutcome
import uniffi.omatodo_ffi.Question
import uniffi.omatodo_ffi.SyncSetup

private enum class Step { Choose, Folder, Start, Join, JoinAsk }

@Composable
private fun Heading(text: String) {
    Text(text, style = MaterialTheme.typography.titleLarge, color = LocalColors.current.bright, modifier = Modifier.padding(bottom = 12.dp))
}

@Composable
private fun Note(text: String) {
    Text(text, color = LocalColors.current.dim, modifier = Modifier.padding(bottom = 12.dp))
}

private var secureFields = 0

@Composable
private fun Secret(label: String, tag: String, value: String, onChange: (String) -> Unit) {
    val view = LocalView.current
    DisposableEffect(view) {
        val window = (view.context as? Activity)?.window
        if (window != null) {
            if (secureFields == 0) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            secureFields += 1
        }
        onDispose {
            if (window != null) {
                secureFields = (secureFields - 1).coerceAtLeast(0)
                if (secureFields == 0) window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
        }
    }
    OutlinedTextField(
        value = value, onValueChange = onChange, label = { Text(label) }, singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
        modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp).testTag(tag),
    )
}

/** First start: this phone alone, or syncing with the computer through a folder. */
@Composable
fun SetupScreen(worker: CoreWorker, startAt: Boolean = false) {
    val context = LocalContext.current
    var step by remember { mutableStateOf(if (startAt) Step.Folder else Step.Choose) }
    var message by remember { mutableStateOf<String?>(null) }
    var passphrase by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var name by remember { mutableStateOf(Build.MODEL ?: "Phone") }
    var counts by remember { mutableStateOf("") }
    val picked = worker.folder.target !is NoFolder

    fun next() = worker.run({ core -> core.folderHasSync() }) { has -> step = if (has) Step.Join else Step.Start }

    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree: Uri? ->
        if (tree == null) return@rememberLauncherForActivityResult
        if (!DocumentFolder.accepts(tree)) {
            message = DocumentFolder.REFUSED
            return@rememberLauncherForActivityResult
        }
        try {
            context.contentResolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        } catch (_: SecurityException) {
            message = "Android didn't grant folder access; try picking the folder again"
            return@rememberLauncherForActivityResult
        }
        worker.useFolder(DocumentFolder(context, tree), tree)
        message = null
        next()
    }

    Column(Modifier.fillMaxSize().systemBarsPadding().verticalScroll(rememberScrollState()).padding(24.dp)) {
        when (step) {
            Step.Choose -> {
                Heading("omatodo")
                Note("Your to-dos stay on this phone. To see the same list on your computer, keep a folder in sync with a sync app (such as Syncthing-Fork) and pick it here.")
                MainButton(onClick = { worker.markSetUp() }, modifier = Modifier.fillMaxWidth()) { Text("Use omatodo on this phone") }
                Spacer(Modifier.height(8.dp))
                TextButton(onClick = { step = Step.Folder }, modifier = Modifier.fillMaxWidth()) { Text("Sync with your computer") }
            }
            Step.Folder -> {
                Heading("The sync folder")
                Note("Pick the folder your sync app keeps on this phone (the one your computer syncs too). omatodo only reaches that folder.")
                MainButton(onClick = {
                    pick.launch(DocumentsContract.buildDocumentUri(DocumentFolder.PHONE_STORAGE, "primary:Sync"))
                }, modifier = Modifier.fillMaxWidth()) { Text("Pick the folder") }
                if (picked) TextButton(onClick = { next() }, modifier = Modifier.fillMaxWidth()) { Text("Use this folder") }
            }
            Step.Start -> {
                Heading("Sync this folder")
                Note("This folder has no omatodo sync yet. Choose a passphrase: every device that joins needs it. It can't be recovered.")
                Secret("Passphrase", "passphrase", passphrase) { passphrase = it }
                Secret("Passphrase again", "passphrase-again", again) { again = it }
                OutlinedTextField(name, { name = it }, label = { Text("This phone's name") }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("name"))
                Spacer(Modifier.height(12.dp))
                MainButton(onClick = {
                    val problem = uniffi.omatodo_ffi.passphraseProblem(passphrase)
                    when {
                        problem != null -> message = problem
                        passphrase != again -> message = "The two passphrases differ: type it again"
                        else -> worker.syncCall({ core -> core.syncStart(passphrase, name, worker.clock.now()) }) { worker.markSetUp() }
                    }
                }, modifier = Modifier.fillMaxWidth()) { Text("Start syncing") }
            }
            Step.Join -> {
                Heading("Join sync")
                Note("This folder already has omatodo sync. Type its passphrase.")
                Secret("Passphrase", "passphrase", passphrase) { passphrase = it }
                OutlinedTextField(name, { name = it }, label = { Text("This phone's name") }, singleLine = true, modifier = Modifier.fillMaxWidth().testTag("name"))
                Spacer(Modifier.height(12.dp))
                MainButton(onClick = {
                    worker.syncCall({ core -> core.syncJoin(passphrase, name, worker.clock.now()) }) { outcome ->
                        when (outcome) {
                            JoinOutcome.Ready -> worker.markSetUp()
                            is JoinOutcome.Ask -> {
                                counts = "This phone has ${outcome.local} to-dos; the shared list has ${outcome.shared}."
                                step = Step.JoinAsk
                            }
                        }
                    }
                }, modifier = Modifier.fillMaxWidth()) { Text("Join") }
            }
            Step.JoinAsk -> {
                Heading("Join sync")
                Note(counts)
                val answer = { choice: JoinAnswer ->
                    worker.syncCall({ core -> core.syncJoinAnswer(passphrase, name, choice, worker.clock.now()) }) { worker.markSetUp() }
                }
                MainButton(onClick = { answer(JoinAnswer.MERGE) }, modifier = Modifier.fillMaxWidth()) { Text("Merge both (items that are clearly the same become one)") }
                TextButton(onClick = { answer(JoinAnswer.USE_SHARED) }, modifier = Modifier.fillMaxWidth()) { Text("Use the shared list (this phone's list is backed up, then replaced)") }
                TextButton(onClick = { answer(JoinAnswer.KEEP_MINE) }, modifier = Modifier.fillMaxWidth()) { Text("Keep this phone's (it becomes the shared list; the others are asked)") }
            }
        }
        val problem by worker.problem.collectAsState()
        (message ?: problem)?.let { Text(it, color = LocalColors.current.yellow, modifier = Modifier.padding(top = 12.dp)) }
    }
}

/** A question sync asks, with its choices as buttons. */
@Composable
fun QuestionDialog(question: Question, onAnswer: (String) -> Unit, onRejoin: (String, (String) -> Unit) -> Unit = { _, _ -> }) {
    // The `p` choice (another device changed the key): the new passphrase is typed right here.
    var typing by remember(question) { mutableStateOf<String?>(null) }
    var said by remember(question) { mutableStateOf<String?>(null) }
    FrameDialog(
        onDismissRequest = { onAnswer("later") },
        text = {
            Column {
                Text(question.text)
                typing?.let { typed ->
                    Spacer(Modifier.height(12.dp))
                    Secret("The new passphrase", "rejoin-passphrase", typed) { typing = it }
                    said?.let { Text(it, color = LocalColors.current.yellow, style = MaterialTheme.typography.bodySmall) }
                }
            }
        },
        confirmButton = {
            Column {
                val typed = typing
                if (typed != null) {
                    TextButton(onClick = { onRejoin(typed) { said = it } }, modifier = Modifier.fillMaxWidth()) { Text("Sync again") }
                    TextButton(onClick = { onAnswer("later") }, modifier = Modifier.fillMaxWidth()) { Text("Later (sync stays paused)") }
                } else {
                    for (choice in question.choices) {
                        TextButton(
                            onClick = { if (choice.key == "p") typing = "" else onAnswer(choice.key) },
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(choice.label) }
                    }
                }
            }
        },
    )
}

/** Settings › Sync: this phone, the other devices, and what can be done. */
@Composable
fun SyncSettings(worker: CoreWorker, onClose: () -> Unit, onSetUp: () -> Unit) {
    val colors = LocalColors.current
    val setup by worker.sync.collectAsState()
    val waiting by worker.waiting.collectAsState()
    val problem by worker.problem.collectAsState()
    var devices by remember { mutableStateOf<List<DeviceRow>>(emptyList()) }
    var removing by remember { mutableStateOf<DeviceRow?>(null) }
    var leaving by remember { mutableStateOf(false) }
    var newPassphrase by remember { mutableStateOf<String?>(null) }
    var newKey by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(setup) { worker.run({ core -> core.syncDevices(worker.clock.now()) }) { devices = it } }

    Column(Modifier.fillMaxSize().systemBarsPadding().verticalScroll(rememberScrollState()).testTag("sync")) {
        TitleLine("Sync", onBack = onClose)
        Column(Modifier.padding(horizontal = Sizes.edge)) {
            when (val s = setup) {
                is SyncSetup.On -> {
                    Note("This phone: ${s.name}")
                    problem?.let { Text(it, color = colors.yellow, modifier = Modifier.padding(bottom = 12.dp)) }
                    waiting?.let { q -> MainButton(onClick = { worker.question.value = q }, modifier = Modifier.fillMaxWidth()) { Text("Answer the question") } }
                    for (device in devices) {
                        Column(Modifier.fillMaxWidth().clickable { removing = device }.padding(vertical = 10.dp)) {
                            Text(device.name, color = colors.foreground)
                            Text(device.detail, color = colors.dim, style = MaterialTheme.typography.bodySmall, modifier = Modifier.testTag("device-detail"))
                        }
                    }
                    Spacer(Modifier.height(16.dp))
                    TextButton(onClick = { newPassphrase = "" }) { Text("Change passphrase…") }
                    TextButton(onClick = { newKey = "" }) { Text("New key (shut out a lost device)…") }
                    TextButton(onClick = { leaving = true }) { Text("Stop syncing here") }
                }
                SyncSetup.Off -> {
                    Note("Sync is off: your to-dos stay on this phone.")
                    MainButton(onClick = onSetUp, modifier = Modifier.fillMaxWidth()) { Text("Sync with your computer") }
                }
                SyncSetup.KeyLost -> {
                    Note("This phone lost its sync key (after a reset, or a damaged key). Set sync up again: your list stays.")
                    MainButton(onClick = onSetUp, modifier = Modifier.fillMaxWidth()) { Text("Set up again") }
                }
                SyncSetup.Copied -> {
                    Note("This list was copied from another phone. Set sync up again to use it here as a new device.")
                    MainButton(onClick = onSetUp, modifier = Modifier.fillMaxWidth()) { Text("Set up again") }
                }
            }
        }
    }

    removing?.let { device ->
        FrameDialog(
            onDismissRequest = { removing = null },
            text = { Text("Remove ${device.name} from sync? Its changes are no longer waited for, on every device.") },
            confirmButton = {
                TextButton(onClick = {
                    removing = null
                    worker.syncCall({ core -> core.syncRemoveDevice(device.id, worker.clock.now()) }) {
                        worker.run({ core -> core.syncDevices(worker.clock.now()) }) { devices = it }
                    }
                }) { Text("Remove") }
            },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }
    if (leaving) {
        FrameDialog(
            onDismissRequest = { leaving = false },
            text = { Text("Stop syncing on this phone? Your list stays here; the folder no longer gets its changes.") },
            confirmButton = {
                TextButton(onClick = {
                    leaving = false
                    worker.syncCall({ core -> core.syncLeave() })
                }) { Text("Stop syncing") }
            },
            dismissButton = { TextButton(onClick = { leaving = false }) { Text("Cancel") } },
        )
    }
    newPassphrase?.let { typed ->
        var again by remember { mutableStateOf("") }
        var said by remember { mutableStateOf<String?>(null) }
        FrameDialog(
            onDismissRequest = { newPassphrase = null },
            text = {
                Column {
                    Secret("New passphrase", "new-passphrase", typed) { newPassphrase = it }
                    Secret("New passphrase again", "new-passphrase-again", again) { again = it }
                    Text(
                        said ?: "Devices that join from now on use it; devices already set up keep their key.",
                        color = LocalColors.current.dim, style = MaterialTheme.typography.bodySmall,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val chosen = newPassphrase.orEmpty()
                    val problem = uniffi.omatodo_ffi.passphraseProblem(chosen)
                    when {
                        problem != null -> said = problem
                        chosen != again -> said = "The two passphrases differ: type it again"
                        else -> {
                            newPassphrase = null
                            worker.syncCall({ core -> core.syncChangePassphrase(chosen) })
                        }
                    }
                }) { Text("Change") }
            },
            dismissButton = { TextButton(onClick = { newPassphrase = null }) { Text("Cancel") } },
        )
    }
    newKey?.let { typed ->
        var again by remember { mutableStateOf("") }
        var said by remember { mutableStateOf<String?>(null) }
        FrameDialog(
            onDismissRequest = { newKey = null },
            text = {
                Column {
                    Text(
                        "For a lost or stolen device: with a new key it can't read anything new. Every other device asks for the new passphrase once, then syncs as before.",
                    )
                    Spacer(Modifier.height(12.dp))
                    Secret("New passphrase", "new-key", typed) { newKey = it }
                    Secret("New passphrase again", "new-key-again", again) { again = it }
                    said?.let { Text(it, color = LocalColors.current.yellow, style = MaterialTheme.typography.bodySmall) }
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val chosen = newKey.orEmpty()
                    val problem = uniffi.omatodo_ffi.passphraseProblem(chosen)
                    when {
                        problem != null -> said = problem
                        chosen != again -> said = "The two passphrases differ: type it again"
                        else -> {
                            newKey = null
                            worker.syncCall({ core -> core.syncNewKey(chosen, worker.clock.now()) })
                        }
                    }
                }) { Text("Change the key") }
            },
            dismissButton = { TextButton(onClick = { newKey = null }) { Text("Cancel") } },
        )
    }
}
