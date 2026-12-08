package io.github.bttglc.omatodo

import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import uniffi.omatodo_ffi.DayOrder
import uniffi.omatodo_ffi.LogbookChoice
import uniffi.omatodo_ffi.PhoneSettings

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

    Column(Modifier.fillMaxSize().systemBarsPadding().verticalScroll(rememberScrollState()).testTag("settings")) {
        TitleLine("Settings", onBack = onClose)
        val s = settings ?: return@Column
        Heading("Completed to-dos leave their list")
        Column(Modifier.selectableGroup()) {
            Option("A moment after", s.logbook == LogbookChoice.SOON) { save(s.copy(logbook = LogbookChoice.SOON)) }
            Option("At the end of the day", s.logbook == LogbookChoice.DAILY) { save(s.copy(logbook = LogbookChoice.DAILY)) }
        }
        Heading("Dates typed as")
        Column(Modifier.selectableGroup()) {
            for ((label, order) in listOf("YYYY-MM-DD" to DayOrder.YEAR_MONTH_DAY, "DD-MM-YYYY" to DayOrder.DAY_MONTH_YEAR, "MM-DD-YYYY" to DayOrder.MONTH_DAY_YEAR)) {
                Option(label, s.dateOrder == order) { save(s.copy(dateOrder = order)) }
            }
        }
        Heading("Notifications")
        Toggle("Reminders", s.reminders) { save(s.copy(reminders = it)) }
        Toggle("Deadline notice", s.deadlines) { save(s.copy(deadlines = it)) }
        Row(
            Modifier.fillMaxWidth().heightIn(min = Sizes.touch).clickable { askingTime = true }.padding(start = lead(), end = Sizes.edge),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Deadline notice at", color = colors.foreground, modifier = Modifier.weight(1f))
            Text(s.deadlineTime, color = colors.accent)
        }
        if (askingTime) {
            var typed by remember { mutableStateOf(TextFieldValue(s.deadlineTime, TextRange(s.deadlineTime.length))) }
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            fun saveTime() {
                val clean = typed.text.trim()
                if (Regex("([01]?\\d|2[0-3]):[0-5]\\d").matches(clean)) {
                    askingTime = false
                    save(s.copy(deadlineTime = clean.padStart(5, '0')))
                }
            }
            FrameDialog(
                onDismissRequest = { askingTime = false },
                title = "Deadline notice at",
                text = {
                    TextField(
                        typed, { typed = it }, singleLine = true,
                        placeholder = { Text("09:00") },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { saveTime() }),
                        modifier = Modifier.fillMaxWidth().focusRequester(focus).testTag("time-field"),
                    )
                },
                confirmButton = { TextButton(onClick = ::saveTime) { Text("Set") } },
                dismissButton = { TextButton(onClick = { askingTime = false }) { Text("Cancel") } },
            )
        }
    }
}

@Composable
private fun Heading(text: String) {
    SectionHeader(text, LocalColors.current.accent, Modifier.padding(start = Sizes.edge, end = Sizes.edge, top = Sizes.section, bottom = 4.dp))
}

@Composable
private fun Option(label: String, chosen: Boolean, onChoose: () -> Unit) {
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = Sizes.touch).selectable(selected = chosen, role = Role.RadioButton, onClick = onChoose).padding(end = Sizes.edge),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioMark(chosen)
        Text(label, color = colors.foreground, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun Toggle(label: String, on: Boolean, onChange: (Boolean) -> Unit) {
    // One control for TalkBack: the label, a switch, and whether it is on. Drawn as the terminal's checkbox.
    val colors = LocalColors.current
    Row(
        Modifier.fillMaxWidth().heightIn(min = Sizes.touch).toggleable(value = on, role = Role.Switch, onValueChange = onChange)
            .padding(start = lead(), end = Sizes.edge),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = colors.foreground, modifier = Modifier.weight(1f))
        OnOffSwitch(on)
    }
}
