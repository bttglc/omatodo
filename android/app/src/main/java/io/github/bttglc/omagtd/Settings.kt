package io.github.bttglc.omagtd

import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.omagtd_ffi.DayOrder
import uniffi.omagtd_ffi.LogbookChoice
import uniffi.omagtd_ffi.PhoneSettings

/**
 * Settings › General: the computer's settings that mean something on a phone (when completed
 * to-dos leave, how typed dates read, which notices to give and when). They stay on this phone.
 */
@Composable
fun GeneralSettings(worker: CoreWorker, onClose: () -> Unit) {
    val colors = LocalColors.current
    var settings by remember { mutableStateOf<PhoneSettings?>(null) }
    var askingTime by remember { mutableStateOf(false) }
    LaunchedEffect(worker) { worker.run({ core -> core.settings() }) { settings = it } }
    fun save(changed: PhoneSettings) {
        settings = changed
        worker.run({ core -> core.setSettings(changed) }) { worker.refresh() }
    }

    Column(Modifier.fillMaxSize().systemBarsPadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).testTag("settings")) {
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Settings", color = colors.bright, fontWeight = FontWeight.Bold, fontSize = 22.sp, modifier = Modifier.weight(1f))
            TextButton(onClick = onClose) { Text("Close") }
        }
        val s = settings ?: return@Column
        Heading("Completed to-dos leave their list")
        Option("A moment after", s.logbook == LogbookChoice.SOON) { save(s.copy(logbook = LogbookChoice.SOON)) }
        Option("At the end of the day", s.logbook == LogbookChoice.DAILY) { save(s.copy(logbook = LogbookChoice.DAILY)) }
        Heading("Dates typed as")
        for ((label, order) in listOf("YYYY-MM-DD" to DayOrder.YEAR_MONTH_DAY, "DD-MM-YYYY" to DayOrder.DAY_MONTH_YEAR, "MM-DD-YYYY" to DayOrder.MONTH_DAY_YEAR)) {
            Option(label, s.dateOrder == order) { save(s.copy(dateOrder = order)) }
        }
        Heading("Notifications")
        Toggle("Reminders", s.reminders) { save(s.copy(reminders = it)) }
        Toggle("Deadline notice", s.deadlines) { save(s.copy(deadlines = it)) }
        Row(Modifier.fillMaxWidth().height(48.dp).clickable { askingTime = true }, verticalAlignment = Alignment.CenterVertically) {
            Text("Deadline notice at ${s.deadlineTime}", color = colors.foreground)
        }
        if (askingTime) {
            var typed by remember { mutableStateOf(s.deadlineTime) }
            AlertDialog(
                onDismissRequest = { askingTime = false },
                title = { Text("Deadline notice at") },
                text = { TextField(typed, { typed = it }, singleLine = true, placeholder = { Text("09:00") }, modifier = Modifier.testTag("time-field")) },
                confirmButton = {
                    TextButton(onClick = {
                        if (Regex("([01]?\\d|2[0-3]):[0-5]\\d").matches(typed.trim())) {
                            askingTime = false
                            save(s.copy(deadlineTime = typed.trim().padStart(5, '0')))
                        }
                    }) { Text("Set") }
                },
                dismissButton = { TextButton(onClick = { askingTime = false }) { Text("Cancel") } },
            )
        }
    }
}

@Composable
private fun Heading(text: String) {
    Text(text, color = LocalColors.current.accent, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 20.dp, bottom = 4.dp))
}

@Composable
private fun Option(label: String, chosen: Boolean, onChoose: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().height(48.dp).selectable(selected = chosen, role = Role.RadioButton, onClick = onChoose),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = colors.foreground, fontWeight = if (chosen) FontWeight.Bold else FontWeight.Normal, modifier = Modifier.weight(1f))
        if (chosen) Text("✓", color = colors.accent)
    }
}

@Composable
private fun Toggle(label: String, on: Boolean, onChange: (Boolean) -> Unit) {
    // One control for TalkBack: the label, a switch, and whether it is on.
    Row(
        Modifier.fillMaxWidth().height(48.dp).toggleable(value = on, role = Role.Switch, onValueChange = onChange),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = LocalColors.current.foreground, modifier = Modifier.weight(1f))
        Switch(checked = on, onCheckedChange = null)
    }
}
