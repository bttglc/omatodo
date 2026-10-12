package io.github.bttglc.omagtd

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import kotlinx.coroutines.delay

/** A settings screen opened from the home screen's menu. */
private enum class Settings { Sync, Theme }

/** The whole phone app: home (the lists, areas and projects), a list, and settings. */
@Composable
fun OmagtdApp(worker: CoreWorker) {
    val palette by worker.palette.collectAsState()
    val colors = colorsFrom(palette, isSystemInDarkTheme())
    val setUp by worker.setUp.collectAsState()
    val question by worker.question.collectAsState()
    val atHome by worker.atHome.collectAsState()
    val searching by worker.searching.collectAsState()
    var settings by remember { mutableStateOf<Settings?>(null) }
    var settingUp by remember { mutableStateOf(false) }
    LaunchedEffect(worker) {
        worker.refresh()
        worker.sync()
        while (true) {
            delay(30_000)
            worker.refresh()
            worker.sync()
        }
    }
    BackHandler(enabled = setUp && !settingUp && (settings != null || searching || !atHome)) {
        when {
            settings != null -> settings = null
            searching -> worker.searching.value = false
            else -> worker.home()
        }
    }
    CompositionLocalProvider(LocalColors provides colors) {
        MaterialTheme(colorScheme = colors.scheme) {
            Box(Modifier.fillMaxSize().background(colors.background)) {
                when {
                    !setUp -> SetupScreen(worker)
                    settingUp -> SetupScreen(worker, startAt = true)
                    settings == Settings.Sync -> SyncSettings(worker, onClose = { settings = null }, onSetUp = { settingUp = true })
                    settings == Settings.Theme -> ThemeSettings(worker, onClose = { settings = null })
                    searching -> SearchScreen(worker)
                    atHome -> HomeScreen(worker, onSync = { settings = Settings.Sync }, onTheme = { settings = Settings.Theme })
                    else -> ListScreen(worker)
                }
                question?.let { q -> QuestionDialog(q) { key -> worker.answer(key) } }
            }
        }
    }
    LaunchedEffect(worker.sync.collectAsState().value) {
        if (worker.sync.value is uniffi.omagtd_ffi.SyncSetup.On) settingUp = false
    }
}
