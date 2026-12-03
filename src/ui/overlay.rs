//! Centered pop-ups over the list: pickers (find, move, tags, keys, countries, links), settings,
//! notes, the checklist and the holiday question.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;
use unicode_segmentation::UnicodeSegmentation;

use super::{selection_style, text};
use crate::app::editor::TextArea;
use crate::app::picker::Picker;
use crate::app::{App, ChecklistState};
use crate::domain::task::Status;
use crate::theme::Theme;

pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

fn frame_block(theme: &Theme, title: String) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme.accent))
        .title(Span::styled(title, Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)))
}

pub fn notes(frame: &mut Frame, area: Rect, theme: &Theme, task_title: &str, editor: &TextArea) {
    let rect = centered(area, (area.width * 7 / 10).max(30), (area.height * 6 / 10).max(8));
    frame.render_widget(Clear, rect);
    let title = format!(" Notes · {} ", text::fit(task_title, (rect.width as usize).saturating_sub(12)));
    // A column of room on each side, as the other overlays have.
    let block = frame_block(theme, title).padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    // Soft-wrap each line to the box; find the display line and column of the cursor.
    let (row, col) = editor.cursor_row_col();
    let mut display: Vec<String> = Vec::new();
    let mut cursor = (0, 0);
    for (r, line) in editor.text().split('\n').enumerate() {
        let graphemes: Vec<&str> = line.graphemes(true).collect();
        let clamped_col = col.min(graphemes.len());
        let segments = text::wrap(line, inner.width as usize);
        for (s, &(start, end)) in segments.iter().enumerate() {
            let last = s + 1 == segments.len();
            if r == row && clamped_col >= start && (clamped_col < end || last) {
                cursor = (display.len(), text::width(&graphemes[start..clamped_col].concat()));
            }
            display.push(graphemes[start..end].concat());
        }
    }
    let scroll = cursor.0.saturating_sub(inner.height as usize - 1);
    let lines: Vec<Line> = display
        .into_iter()
        .skip(scroll)
        .take(inner.height as usize)
        .map(|l| Line::styled(l, Style::new().fg(theme.fg)))
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    let x = inner.x + (cursor.1 as u16).min(inner.width - 1);
    frame.set_cursor_position((x, inner.y + (cursor.0 - scroll) as u16));
}

/// "Show public holidays?" at start: Enter picks a country, n not now, d never.
pub fn holiday_prompt(frame: &mut Frame, area: Rect, theme: &Theme) {
    let rect = centered(area, 58.min(area.width), 6);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, " Holidays ".to_string());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines = vec![
        Line::styled(" Show public holidays?", Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)),
        Line::styled(" They're fetched once for your country, then kept offline.", Style::new().fg(theme.fg)),
        Line::from(vec![
            Span::styled(" Enter", Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(" pick a country · ", Style::new().fg(theme.dim)),
            Span::styled("n", Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(" not now · ", Style::new().fg(theme.dim)),
            Span::styled("d", Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(" don't ask again", Style::new().fg(theme.dim)),
        ]),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Settings › Sync: the folder, this device, the other devices, and what can be done.
pub fn sync(frame: &mut Frame, area: Rect, app: &App, cursor: usize) {
    use crate::app::sync_ui::{short_path, SyncRow};
    let theme = app.theme();
    let rows = app.sync_rows();
    let problem = app.sync_problem();
    let rect = centered(area, 72.min(area.width), rows.len() as u16 + 4 + if problem.is_some() { 2 } else { 0 });
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, " Sync ".to_string());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 || inner.width < 10 {
        return;
    }
    let folder = app.sync_folder().and_then(|root| root.parent().map(short_path));
    for (i, row) in rows.iter().enumerate() {
        let y = inner.y + 1 + i as u16;
        if y >= inner.bottom() {
            break;
        }
        let (name, shown, dim) = match row {
            SyncRow::Folder => ("Sync folder".to_string(), folder.clone().unwrap_or_else(|| "Off · Enter to choose".to_string()), false),
            SyncRow::ThisDevice => ("This device".to_string(), app.sync_device_name().unwrap_or_default(), false),
            SyncRow::Device { name, detail, .. } => (format!("  {name}"), detail.clone(), true),
            SyncRow::ChangePassphrase => ("Change passphrase…".to_string(), String::new(), false),
            SyncRow::NewKey => ("New key (shut out a lost device)…".to_string(), String::new(), false),
            SyncRow::Stop => ("Stop syncing here".to_string(), String::new(), false),
        };
        let shown = text::fit(&shown, (inner.width as usize).saturating_sub(text::width(&name) + 4));
        let gap = (inner.width as usize).saturating_sub(text::width(&name) + text::width(&shown) + 3);
        let value_style = if dim { Style::new().fg(theme.dim) } else { Style::new().fg(theme.accent).add_modifier(Modifier::BOLD) };
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(name, Style::new().fg(theme.fg)),
            Span::raw(" ".repeat(gap)),
            Span::styled(shown, value_style),
            Span::raw(" "),
        ]);
        let style = if i == cursor { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(style), Rect::new(inner.x, y, inner.width, 1));
    }
    if let Some(problem) = problem {
        let y = inner.y + 2 + rows.len() as u16;
        if y < inner.bottom() {
            let note = text::fit(&format!(" {problem}"), inner.width as usize);
            frame.render_widget(Paragraph::new(Line::styled(note, Style::new().fg(theme.yellow))), Rect::new(inner.x, y, inner.width, 1));
        }
    }
}

/// A question sync asks, with its choices on keys.
pub fn sync_question(frame: &mut Frame, area: Rect, app: &App, question: &crate::app::sync_ui::SyncQuestion) {
    use crate::app::sync_ui::SyncQuestion as Q;
    use crate::sync::engine::ReturnReason;
    let theme = app.theme();
    let (title, text, choices): (&str, Vec<String>, Vec<(&str, String)>) = match question {
        Q::Join { local, shared } => (
            " Join sync ",
            vec![format!("This computer has {local} to-dos; the shared list has {shared}.")],
            vec![
                ("m", "Merge both (items that are clearly the same become one)".into()),
                ("s", "Use the shared list (this computer's list is backed up, then replaced)".into()),
                ("k", "Keep this computer's (it becomes the shared list; the others are asked)".into()),
                ("Esc", "cancel".into()),
            ],
        ),
        Q::Return { reason: ReturnReason::NewKey, .. } => (
            " Sync ",
            vec![
                "Another device changed this folder's key (one may have been lost).".to_string(),
                "Sync waits here until you type the new passphrase; nothing is lost.".to_string(),
            ],
            vec![("p", "Type the new passphrase".into()), ("Esc", "later (sync stays paused)".into())],
        ),
        Q::NewKey => (
            " Sync ",
            vec![
                "Change the folder's key, with a new passphrase?".to_string(),
                "For a lost or stolen device: it can't read anything new. Every other device asks".to_string(),
                "for the new passphrase once, then syncs as before.".to_string(),
            ],
            vec![("y", "Change the key".into()), ("n", "Keep it".into())],
        ),
        Q::Return { reason, by } => (
            " Sync ",
            vec![match reason {
                ReturnReason::Removed { .. } => match by {
                    Some(name) => format!("This device was removed from sync on {name}."),
                    None => "This device was removed from sync.".to_string(),
                },
                ReturnReason::NewHistory => "Another device made its own list the shared one.".to_string(),
                ReturnReason::Gap { .. } => "Some changes this device never got are no longer in the folder.".to_string(),
                ReturnReason::NewKey => unreachable!("asked above"),
            }],
            vec![
                ("u", "Get up to date with the shared list (this device's list is backed up)".into()),
                ("m", "Merge (nothing is lost; newest change wins)".into()),
                ("Esc", "later (sync stays paused)".into()),
            ],
        ),
        Q::MassChange { name, removed, .. } => (
            " Sync ",
            vec![format!("{name}'s changes would remove {removed} to-dos.")],
            vec![("a", "Apply them (a backup is kept daily)".into()), ("n", "Not now (sync stays paused)".into())],
        ),
        Q::Copied => (
            " Sync ",
            vec!["This database was copied from another device, so it doesn't sync.".to_string()],
            vec![("Enter", "Set up sync again, as a new device".into()), ("Esc", "later".into())],
        ),
        Q::RemoveDevice { name, .. } => (
            " Sync ",
            vec![format!("Remove {name} from sync?"), "Its changes are no longer waited for; if it comes back, it is asked first.".to_string()],
            vec![("y", "Remove".into()), ("n", "Keep it".into())],
        ),
        Q::Leave => (
            " Sync ",
            vec!["Stop syncing on this device?".to_string(), "Its list stays here; the other devices stop waiting for it.".to_string()],
            vec![("y", "Stop syncing here".into()), ("n", "Keep syncing".into())],
        ),
    };
    let width = 74.min(area.width);
    let rect = centered(area, width, (text.len() + choices.len() + 4) as u16);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, title.to_string());
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let room = (inner.width as usize).saturating_sub(2);
    let mut lines: Vec<Line> = text
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let style = if i == 0 { Style::new().fg(theme.bright).add_modifier(Modifier::BOLD) } else { Style::new().fg(theme.fg) };
            Line::styled(format!(" {}", text::fit(t, room)), style)
        })
        .collect();
    lines.push(Line::raw(""));
    for (key, what) in choices {
        lines.push(Line::from(vec![
            Span::styled(format!(" {key:<5} "), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(text::fit(&what, room.saturating_sub(7)), Style::new().fg(theme.fg)),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The settings popup: one row per setting, its value on the right, the cursor row highlighted.
pub fn settings(frame: &mut Frame, area: Rect, app: &App, cursor: usize) {
    use crate::app::settings::{label, rows, value};
    let theme = app.theme();
    let rows = rows(app.config());
    let rect = centered(area, 60.min(area.width), rows.len() as u16 + 4);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, " Settings ".to_string())
;
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 || inner.width < 10 {
        return;
    }
    for (i, row) in rows.iter().enumerate() {
        let y = inner.y + 1 + i as u16;
        if y >= inner.bottom() {
            break;
        }
        let shown = match row {
            crate::app::settings::Row::Sync => app
                .sync_folder()
                .and_then(|root| root.parent().map(crate::app::sync_ui::short_path))
                .unwrap_or_else(|| "Off".to_string()),
            _ => value(*row, app.config(), app.prefers_light()),
        };
        let name = text::fit(label(*row), (inner.width as usize).saturating_sub(text::width(&shown) + 4));
        let gap = (inner.width as usize).saturating_sub(text::width(&name) + text::width(&shown) + 3);
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(name, Style::new().fg(theme.fg)),
            Span::raw(" ".repeat(gap)),
            Span::styled(shown, Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::raw(" "),
        ]);
        let style = if i == cursor { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(style), Rect::new(inner.x, y, inner.width, 1));
    }
}

pub fn picker(frame: &mut Frame, area: Rect, theme: &Theme, picker: &Picker) {
    let matches = picker.matches();
    // Most of a wide list; in a narrow one, nearly all of it (lines cut short help no one).
    let width = (area.width * 8 / 10).max(area.width.saturating_sub(4).min(64)).max(40).min(area.width);
    let tallest = area.height.saturating_sub(4).max(6);
    let height = (matches.len().min(u16::MAX as usize) as u16).saturating_add(4).clamp(6, tallest);
    let rect = centered(area, width, height);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, format!(" {} ", picker.title));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 2 || inner.width < 4 {
        return;
    }
    let query = text::tail(picker.query.before_cursor(), inner.width as usize - 3);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("› ", Style::new().fg(theme.accent)),
            Span::styled(query.to_string(), Style::new().fg(theme.bright)),
        ])),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    frame.set_cursor_position((inner.x + 2 + text::width(query) as u16, inner.y));

    let visible = (inner.height - 1) as usize;
    let first = picker.selected.saturating_sub(visible.saturating_sub(1));
    for (row, (i, found)) in matches.iter().enumerate().skip(first).take(visible).enumerate() {
        let item = found.item;
        let hint = if item.hint.is_empty() { String::new() } else { format!("  {}", item.hint) };
        let label = text::fit(&item.label, (inner.width as usize).saturating_sub(text::width(&hint) + 2));
        // Matched letters in the accent color, so it's clear why a row is there.
        let base = Style::new().fg(if item.muted { theme.dim } else { theme.fg });
        let lit = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
        // Whole graphemes (a flag, an accent typed as two characters), lit if any of their letters
        // matched; runs of one style share a span.
        let mut spans = vec![Span::raw(" ")];
        let mut run = (String::new(), base);
        let mut n = 0;
        // A cut label ends in "…", which stands for what's missing, never a matched letter.
        let kept = if label == item.label { usize::MAX } else { label.chars().count().saturating_sub(1) };
        for g in label.graphemes(true) {
            let chars = g.chars().count();
            let style = if (n..n + chars).any(|i| i < kept && found.highlights.contains(&i)) { lit } else { base };
            n += chars;
            if style != run.1 && !run.0.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut run.0), run.1));
            }
            run = (run.0 + g, style);
        }
        spans.push(Span::styled(run.0, run.1));
        spans.push(Span::styled(hint, Style::new().fg(theme.dim)));
        let line = Line::from(spans);
        let style = if i == picker.selected { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(style), Rect::new(inner.x, inner.y + 1 + row as u16, inner.width, 1));
    }
    // An empty list says why instead of staying blank.
    let typed = picker.query.text().trim();
    if matches.is_empty() && !typed.is_empty() {
        let trash = if picker.title == "Find" { " (the Trash isn't searched)" } else { "" };
        let note = text::fit(&format!(" Nothing matches \"{typed}\"{trash}"), inner.width as usize);
        frame.render_widget(Paragraph::new(Line::styled(note, Style::new().fg(theme.dim))), Rect::new(inner.x, inner.y + 1, inner.width, 1));
    }
}

pub fn checklist(frame: &mut Frame, area: Rect, app: &App, state: &ChecklistState) {
    let theme = app.theme();
    let icon_set = app.config().icons;
    let items = app.world().checklist(state.task);
    let title = app.world().task(state.task).map_or(String::new(), |t| t.title.clone());
    let rows = items.len() + usize::from(matches!(state.edit, Some((_, None)))) ;
    let rect = centered(area, 60.min(area.width), (rows as u16 + 2).clamp(5, 24));
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, format!(" Checklist · {} ", text::fit(&title, 40)))
;
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 || inner.width < 6 {
        return;
    }
    if items.is_empty() && state.edit.is_none() {
        frame.render_widget(
            Paragraph::new(Line::styled(" No items yet — press n to add one", Style::new().fg(theme.dim))),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        return;
    }
    let editing = state.edit.as_ref();
    let visible = inner.height as usize;
    let focus_row = if matches!(editing, Some((_, None))) {
        items.len()
    } else {
        state.cursor.min(items.len().saturating_sub(1))
    };
    let scroll = focus_row.saturating_sub(visible.saturating_sub(1));
    let mut y = inner.y;
    for (i, item) in items.iter().enumerate().skip(scroll) {
        if y >= inner.bottom() {
            break;
        }
        let status = if item.done { Status::Completed } else { Status::Open };
        let glyph = super::icons::checkbox(icon_set, status);
        let prefix = 1 + text::width(glyph) + 1;
        let (body, cursor) = match editing {
            Some((editor, Some(id))) if *id == item.id => {
                (editor.text().to_string(), Some(prefix + text::width(editor.before_cursor())))
            }
            _ => (item.title.clone(), None),
        };
        let style = if item.done { Style::new().fg(theme.dim) } else { Style::new().fg(theme.fg) };
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(glyph, Style::new().fg(if item.done { theme.accent } else { theme.fg })),
            Span::raw(" "),
            Span::styled(text::fit(&body, (inner.width as usize).saturating_sub(prefix)), style),
        ]);
        let row_style = if i == state.cursor && editing.is_none() { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(row_style), Rect::new(inner.x, y, inner.width, 1));
        if let Some(col) = cursor {
            frame.set_cursor_position((inner.x + (col as u16).min(inner.width.saturating_sub(1)), y));
        }
        y += 1;
    }
    if let Some((editor, None)) = editing
        && y < inner.bottom()
    {
        let glyph = super::icons::checkbox(icon_set, Status::Open);
        let prefix = 1 + text::width(glyph) + 1;
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(glyph, Style::new().fg(theme.accent)),
            Span::raw(" "),
            Span::styled(editor.text().to_string(), Style::new().fg(theme.bright)),
        ]);
        frame.render_widget(Paragraph::new(line), Rect::new(inner.x, y, inner.width, 1));
        frame.set_cursor_position((inner.x + ((prefix + text::width(editor.before_cursor())) as u16).min(inner.width.saturating_sub(1)), y));
    }
}
