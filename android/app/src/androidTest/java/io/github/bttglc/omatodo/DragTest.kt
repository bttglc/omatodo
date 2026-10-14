package io.github.bttglc.omatodo

import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.test.IdlingResource
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.omatodo_ffi.AddResult
import uniffi.omatodo_ffi.Moment
import uniffi.omatodo_ffi.Omatodo
import uniffi.omatodo_ffi.RowKind

@RunWith(AndroidJUnit4::class)
class DragTest {
    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val clock = Clock { Moment(1_791_788_400_000, 120) }

    private fun worker(): CoreWorker {
        val dir = Folders.context.cacheDir.resolve("drag-${System.nanoTime()}").apply { mkdirs() }
        val core = Omatodo.open(dir.resolve("omatodo.db").path, dir.path, "fingerprint", NoFolder, MemoryKeySafe())
        return CoreWorker(core, clock)
    }

    private fun show(worker: CoreWorker, place: String) {
        rule.registerIdlingResource(object : IdlingResource {
            override val isIdleNow: Boolean get() = worker.isIdle
        })
        worker.open(place)
        rule.setContent { OmatodoApp(worker) }
        rule.waitForIdle()
    }

    private fun CoreWorker.added(line: String, place: String = "today"): Long = (core.add(line, place, true, clock.now()) as AddResult.Added).id

    private fun center(text: String) = rule.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.center

    /** Long-presses a to-do's row, drags it to `to` (root coordinates) and lets go. */
    private fun longPressDrag(id: Long, to: Offset) {
        val row = rule.onNodeWithTag("row-$id")
        val bounds = row.fetchSemanticsNode().boundsInRoot
        row.performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 200)
            val start = center
            val end = to - bounds.topLeft
            repeat(12) { step -> moveTo(start + (end - start) * ((step + 1) / 12f)) }
            up()
        }
        rule.waitForIdle()
    }

    @Test
    fun longPressDragReorders() {
        val w = worker()
        w.added("Alpha")
        w.added("Beta")
        val gamma = w.added("Gamma")
        show(w, "today")
        longPressDrag(gamma, (center("Alpha") + center("Beta")) / 2f)
        assertEquals(listOf("Alpha", "Gamma", "Beta"), w.core.view("today", clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.title })
    }

    @Test
    fun dragToAnotherDayInUpcoming() {
        val w = worker()
        w.added("Dentist tomorrow", "inbox")
        val haircut = w.added("Haircut", "inbox")
        w.core.reschedule(haircut, "2026-10-15", clock.now())
        show(w, "upcoming")
        longPressDrag(haircut, center("Dentist") + Offset(0f, 30f))
        val now = w.core.detail(haircut, clock.now()).`when`
        assertTrue(now, now.startsWith("Tomorrow"))
    }

    /** Long-presses the first of 40 rows, drags it `above` px over the list's bottom, holds `hold` ms, lets go; its new place. */
    private fun dragFirstToTheBottom(above: Float, hold: Long): Int {
        val w = worker()
        val ids = (0 until 40).map { w.added("Item $it") }
        show(w, "today")
        val row = rule.onNodeWithTag("row-${ids[0]}")
        val bounds = row.fetchSemanticsNode().boundsInRoot
        val list = rule.onNodeWithTag("list").fetchSemanticsNode().boundsInRoot
        row.performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 200)
            val end = Offset(center.x, list.bottom - above - bounds.top)
            repeat(12) { step -> moveTo(center + (end - center) * ((step + 1) / 12f)) }
        }
        rule.mainClock.advanceTimeBy(hold)
        row.performTouchInput { up() }
        rule.waitForIdle()
        return w.core.view("today", clock.now()).rows.filter { it.kind == RowKind.TASK }.map { it.id }.indexOf(ids[0])
    }

    @Test
    fun dropNearTheBottomOfTheScreenLandsThere() {
        val at = dragFirstToTheBottom(above = with(rule.density) { 90.dp.toPx() }, hold = 0)
        assertTrue("landed at $at, not at the end of the whole list", at in 5..20)
    }

    /** Held at the list's bottom edge, a dragged row scrolls the list and lands further down. */
    @Test
    fun dragAtTheEdgeScrolls() {
        val at = dragFirstToTheBottom(above = 6f, hold = 1_000)
        assertTrue("landed at $at", at in 22..38)
    }
}
