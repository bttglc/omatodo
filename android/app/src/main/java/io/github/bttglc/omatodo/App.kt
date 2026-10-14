package io.github.bttglc.omatodo

import android.Manifest
import android.content.Intent
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.Alignment
import androidx.compose.foundation.LocalIndication
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay

/** A settings screen opened from the home screen's menu. */
private enum class Settings { Sync, Theme, General }

/** The whole phone app: home (the lists, areas and projects), a list, and settings. */
@Composable
fun OmatodoApp(worker: CoreWorker, notices: NoticePermission = NoAsking, share: ((Intent) -> Unit)? = null) {
    val palettes by worker.palettes.collectAsState()
    val dark = isSystemInDarkTheme()
    val colors = colorsFrom(palettes.pick(dark), dark)
    val setUp by worker.setUp.collectAsState()
    val question by worker.question.collectAsState()
    val atHome by worker.atHome.collectAsState()
    val searching by worker.searching.collectAsState()
    // Saved with the activity, so rotating the phone or a light/dark switch keeps the screen open.
    var settings by rememberSaveable { mutableStateOf<Settings?>(null) }
    var settingUp by rememberSaveable { mutableStateOf(false) }
    val noticeWaiting by worker.noticeWaiting.collectAsState()
    var asking by remember { mutableStateOf(false) }
    val context = LocalContext.current.applicationContext
    val activity = LocalContext.current
    val offer = share ?: { intent: Intent -> activity.startActivity(intent) }
    // Allowed: what was waiting rings now.
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted && notices is SystemNotices) Thread { Reminders.catchUp(context) }.start()
    }
    val typing by worker.typing.collectAsState()
    val opened by worker.opened.collectAsState()
    // Asked once the person isn't typing: a dialog over a typed row would take its words.
    val busy = typing != null || opened != null
    LaunchedEffect(noticeWaiting, busy) {
        if (noticeWaiting && !busy && !notices.granted() && !notices.asked()) asking = true
    }
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(worker, lifecycle) {
        // Only while omatodo is on screen: in the background, the 15-minute work and alarms take over.
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.STARTED) {
            worker.refresh()
            worker.sync()
            while (true) {
                delay(30_000)
                worker.refresh()
                worker.sync()
            }
        }
    }
    BackHandler(enabled = setUp && !settingUp && (settings != null || searching || !atHome)) {
        when {
            settings != null -> settings = null
            searching -> worker.searching.value = false
            else -> worker.home()
        }
    }
    OmatodoTheme(colors) {
        Box(Modifier.fillMaxSize().background(colors.background)) {
            // On a tablet or a phone on its side, the lines stop at a readable width, centered.
            Box(Modifier.fillMaxHeight().widthIn(max = Sizes.widest).align(Alignment.TopCenter)) {
                when {
                    !setUp -> SetupScreen(worker)
                    settingUp -> SetupScreen(worker, startAt = true)
                    settings == Settings.Sync -> SyncSettings(worker, onClose = { settings = null }, onSetUp = { settingUp = true })
                    settings == Settings.Theme -> ThemeSettings(worker, onClose = { settings = null })
                    settings == Settings.General -> GeneralSettings(worker, onClose = { settings = null })
                    searching -> SearchScreen(worker)
                    atHome -> HomeScreen(worker, onSync = { settings = Settings.Sync }, onTheme = { settings = Settings.Theme }, onSettings = { settings = Settings.General }, share = offer)
                    else -> ListScreen(worker)
                }
            }
            question?.let { q -> QuestionDialog(q, onAnswer = { key -> worker.answer(key) }, onRejoin = worker::rejoin) }
            if (asking) {
                FrameDialog(
                    onDismissRequest = { asking = false; notices.markAsked() },
                    text = { Text("omatodo shows a reminder as a notification at its time. Allow notifications?") },
                    confirmButton = {
                        TextButton(onClick = {
                            asking = false
                            notices.markAsked()
                            if (Build.VERSION.SDK_INT >= 33) allow.launch(Manifest.permission.POST_NOTIFICATIONS)
                        }) { Text("Allow") }
                    },
                    dismissButton = { TextButton(onClick = { asking = false; notices.markAsked() }) { Text("Not now") } },
                )
            }
        }
    }
    LaunchedEffect(worker.sync.collectAsState().value) {
        if (worker.sync.value is uniffi.omatodo_ffi.SyncSetup.On) settingUp = false
    }
}

/** omatodo's look around [content]: the palette, Omarchy's font, square shapes, a press in the selection color. */
@Composable
fun OmatodoTheme(colors: OmatodoColors, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalColors provides colors) {
        MaterialTheme(colorScheme = colors.scheme, typography = omatodoTypography(), shapes = omatodoShapes) {
            CompositionLocalProvider(LocalRippleConfiguration provides null, LocalIndication provides PressIndication(colors.selection)) {
                SystemBars(colors.dark)
                content()
            }
        }
    }
}

/** The status and navigation bars' icons, dark on a light palette and light on a dark one. */
@Composable
private fun SystemBars(dark: Boolean) {
    val view = LocalView.current
    if (view.isInEditMode) return
    SideEffect {
        val window = (view.context as? android.app.Activity)?.window ?: return@SideEffect
        WindowCompat.getInsetsController(window, view).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
}
