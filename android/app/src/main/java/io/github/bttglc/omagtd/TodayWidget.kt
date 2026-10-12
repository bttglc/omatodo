package io.github.bttglc.omagtd

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.widget.RemoteViews
import androidx.compose.ui.graphics.toArgb
import uniffi.omagtd_ffi.Moment
import uniffi.omagtd_ffi.Omagtd
import uniffi.omagtd_ffi.RowKind

/** The Today widget: what is open in Today, in the computer's colors; a tap opens Today. */
class TodayWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val app = context.applicationContext
        val result = goAsync()
        Thread {
            try {
                Core.attempt(app).getOrNull()?.let { update(app, it, moment()) }
            } finally {
                result.finish()
            }
        }.start()
    }

    companion object {
        const val OPEN_TODAY = "io.github.bttglc.omagtd.OPEN_TODAY"
        private const val SHOWN = 8

        /** The header ("Today · 3") and each open to-do's line, as Today shows them. */
        fun lines(core: Omagtd, at: Moment): Pair<String, List<String>> {
            val open = core.view("today", at).rows.filter { it.kind == RowKind.TASK && !it.done }
            val header = if (open.isEmpty()) "Today" else "Today · ${open.size}"
            return header to open.map { row -> (row.timed?.let { "$it " } ?: "") + row.title }
        }

        fun openToday(context: Context): Intent = Intent(OPEN_TODAY).setClass(context, MainActivity::class.java)

        /** Draws every Today widget again (after the list changes). */
        fun update(context: Context, core: Omagtd, at: Moment) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, TodayWidget::class.java))
            if (ids.isEmpty()) return
            val (header, lines) = runCatching { lines(core, at) }.getOrElse { return }
            val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
            val colors = colorsFrom(core.palette(), night)
            val shown = if (lines.isEmpty()) "Nothing for today" else {
                lines.take(SHOWN).joinToString("\n") { "○ $it" } + if (lines.size > SHOWN) "\n+${lines.size - SHOWN} more" else ""
            }
            val views = RemoteViews(context.packageName, R.layout.widget_today).apply {
                setTextViewText(R.id.header, header)
                setTextViewText(R.id.lines, shown)
                setTextColor(R.id.header, colors.accent.toArgb())
                setTextColor(R.id.lines, colors.foreground.toArgb())
                setInt(R.id.widget, "setBackgroundColor", colors.background.toArgb())
                val open = PendingIntent.getActivity(
                    context, 0, openToday(context).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
                setOnClickPendingIntent(R.id.widget, open)
            }
            manager.updateAppWidget(ids, views)
        }
    }
}
