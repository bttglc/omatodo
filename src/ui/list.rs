//! The list pane: title, section headers and task rows, with inline title editing.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::{icons, selection_style, text, UiState};
use crate::app::{App, Focus, Mode, Row, Target};
use crate::config::Icons;
use crate::domain::rules::is_today;
use crate::domain::sections::SectionKey;
use crate::domain::task::{ListId, Status, Task};
use crate::theme::{list_color, Theme};

/// Columns before a row's checkbox.
const INDENT: usize = 2;

enum Kind {
    Plain,
    Selected,
    /// The row being typed into; the cursor goes `prefix + text before cursor` columns in.
    Editing { cursor_col: usize },
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App, state: &mut UiState, show_list_hint: bool) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let theme = app.theme();
    let icon_set = app.config().icons;
    let list = app.list();

    // Title line.
    let mut title = vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(icons::list(icon_set, list), Style::new().fg(list_color(theme, list))),
        Span::raw("  "),
        Span::styled(list.title(), Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)),
    ];
    if !app.filter().is_empty() {
        title.push(Span::styled(format!("  /{}", app.filter()), Style::new().fg(theme.accent)));
    }
    if show_list_hint {
        title.push(Span::styled("  1-7 lists", Style::new().fg(theme.dim)));
    }
    frame.render_widget(Paragraph::new(Line::from(title)), Rect::new(area.x, area.y, area.width, 1));

    let body = Rect::new(area.x, area.y + 2.min(area.height), area.width, area.height.saturating_sub(2));
    if body.height == 0 {
        return;
    }
    let width = body.width as usize - 1;
    let lines = build_lines(app, theme, icon_set, width);

    let focus_line = lines.iter().position(|(_, k, _)| matches!(k, Kind::Selected | Kind::Editing { .. }));
    let height = body.height as usize;
    if let Some(s) = focus_line {
        if s < state.list_offset {
            state.list_offset = s;
        } else if s >= state.list_offset + height {
            state.list_offset = s + 1 - height;
        }
    }
    state.list_offset = state.list_offset.min(lines.len().saturating_sub(height));

    for (i, (line, kind, row)) in lines.into_iter().skip(state.list_offset).take(height).enumerate() {
        let rect = Rect::new(body.x, body.y + i as u16, body.width, 1);
        if let Some((row, is_task)) = row {
            let checkbox = is_task.then(|| {
                let start = body.x + INDENT as u16;
                (start, start + text::width(icons::checkbox(app.config().icons, Status::Open)) as u16 + 1)
            });
            state.record_list_row(rect.y, body.x, body.x + body.width, row, checkbox);
        }
        let style = match kind {
            Kind::Selected => selection_style(theme),
            _ => Style::new(),
        };
        if let Kind::Editing { cursor_col } = kind {
            let x = body.x + (cursor_col as u16).min(body.width - 1);
            frame.set_cursor_position((x, rect.y));
        }
        frame.render_widget(Paragraph::new(line).style(style), rect);
    }
}

/// Each line with its style kind and, for clickable lines, `(row index, is a task)`.
type ListLine = (Line<'static>, Kind, Option<(usize, bool)>);

fn build_lines(app: &App, theme: &Theme, icon_set: Icons, width: usize) -> Vec<ListLine> {
    let selected = app.selected_row_index();
    let list_focused = app.focus() == Focus::List;
    let (editing_existing, new_row) = match app.mode() {
        Mode::EditTitle(editor, Target::Existing(id)) => (Some((*id, editor)), None),
        Mode::EditTitle(editor, Target::New { above }) => (None, Some((*above, editor))),
        _ => (None, None),
    };

    let mut lines = Vec::new();
    let push_new_row = |lines: &mut Vec<ListLine>, editor: &crate::app::editor::LineEditor| {
        let (line, kind) = editing_line(theme, icon_set, editor, width);
        lines.push((line, kind, None));
    };

    for (i, row) in app.view().rows.iter().enumerate() {
        let is_selected = Some(i) == selected;
        if is_selected && let Some((true, editor)) = new_row {
            push_new_row(&mut lines, editor);
        }
        match row {
            Row::Header(title, key) => {
                // Breathing room after a section's tasks; consecutive empty days stay compact.
                if i > 0 && matches!(app.view().rows[i - 1], Row::Task(..)) {
                    lines.push((Line::raw(""), Kind::Plain, None));
                }
                let kind = if is_selected && list_focused && new_row.is_none() { Kind::Selected } else { Kind::Plain };
                let clickable = matches!(key, SectionKey::Day(_)).then_some((i, false));
                lines.push((header_line(theme, icon_set, title, key, width), kind, clickable));
            }
            Row::Task(task, key) => {
                if let Some((id, editor)) = editing_existing
                    && id == task.id
                {
                    let (line, kind) = editing_line(theme, icon_set, editor, width);
                    lines.push((line, kind, None));
                } else {
                    let kind = if is_selected && list_focused && new_row.is_none() { Kind::Selected } else { Kind::Plain };
                    lines.push((task_line(app, theme, icon_set, task, key, width), kind, Some((i, true))));
                }
            }
            Row::Empty(message) => {
                if new_row.is_none() {
                    lines.push((
                        Line::styled(
                            format!("{}{message}", " ".repeat(INDENT + 2)),
                            Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC),
                        ),
                        Kind::Plain,
                        None,
                    ));
                }
            }
        }
        if is_selected && let Some((false, editor)) = new_row {
            push_new_row(&mut lines, editor);
        }
    }
    if selected.is_none() && let Some((_, editor)) = new_row {
        push_new_row(&mut lines, editor);
    }
    lines
}

fn header_line(theme: &Theme, icon_set: Icons, title: &str, key: &SectionKey, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ".repeat(INDENT))];
    let mut used = INDENT;
    if *key == SectionKey::Evening {
        let moon = icons::evening(icon_set);
        spans.push(Span::styled(moon, Style::new().fg(theme.evening())));
        spans.push(Span::raw(" "));
        used += text::width(moon) + 1;
    }
    let title = text::fit(title, width.saturating_sub(used));
    used += text::width(&title);
    spans.push(Span::styled(title, Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)));
    let rule = width.saturating_sub(used + 1);
    if rule > 0 {
        spans.push(Span::raw(" "));
        spans.push(Span::styled("─".repeat(rule), Style::new().fg(theme.muted)));
    }
    Line::from(spans)
}

fn task_line(app: &App, theme: &Theme, icon_set: Icons, task: &Task, key: &SectionKey, width: usize) -> Line<'static> {
    let done = task.status != Status::Open;
    let checkbox = icons::checkbox(icon_set, task.status);
    let checkbox_color = match task.status {
        Status::Open => theme.fg,
        Status::Completed => theme.accent,
        Status::Canceled => theme.dim,
    };
    let mut spans = vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(checkbox, Style::new().fg(checkbox_color)),
        Span::raw(" "),
    ];
    let mut used = INDENT + text::width(checkbox) + 1;

    // Today items carry a star (or a moon for This Evening) outside the Today list.
    if app.list() == ListId::Anytime && is_today(task, app.ctx()) {
        let (glyph, color) = if task.evening {
            (icons::evening(icon_set), theme.evening())
        } else {
            (icons::list(icon_set, ListId::Today), theme.yellow)
        };
        spans.push(Span::styled(glyph, Style::new().fg(color)));
        spans.push(Span::raw(" "));
        used += text::width(glyph) + 1;
    }

    let meta = meta_text(app, task, key);
    let notes = if task.notes.is_empty() { "" } else { icons::notes(icon_set) };
    let reserved = used + if notes.is_empty() { 0 } else { text::width(notes) + 1 } + if meta.is_empty() { 0 } else { text::width(&meta) + 2 };
    let title = text::fit(&task.title, width.saturating_sub(reserved));
    let mut title_style = Style::new().fg(if done { theme.dim } else { theme.fg });
    if task.status == Status::Canceled {
        title_style = title_style.add_modifier(Modifier::CROSSED_OUT);
    }
    used += text::width(&title);
    spans.push(Span::styled(title, title_style));
    if !notes.is_empty() {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(notes, Style::new().fg(theme.dim)));
        used += text::width(notes) + 1;
    }
    if !meta.is_empty() {
        let gap = width.saturating_sub(used + text::width(&meta));
        spans.push(Span::raw(" ".repeat(gap.max(1))));
        spans.push(Span::styled(meta, Style::new().fg(theme.dim)));
    }
    Line::from(spans)
}

/// Right-aligned detail: completion date in the Logbook, start date where the section doesn't show it.
fn meta_text(app: &App, task: &Task, key: &SectionKey) -> String {
    match app.list() {
        ListId::Logbook => task
            .stop_time
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map(|t| t.with_timezone(&chrono::Local).format("%b %-d").to_string())
            .unwrap_or_default(),
        ListId::Upcoming if !matches!(key, SectionKey::Day(_)) => {
            task.start_date.map(|d| d.format("%a, %b %-d").to_string()).unwrap_or_default()
        }
        ListId::Today => match task.start_date {
            Some(d) if d < app.ctx().today => d.format("%b %-d").to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn editing_line(theme: &Theme, icon_set: Icons, editor: &crate::app::editor::LineEditor, width: usize) -> (Line<'static>, Kind) {
    let checkbox = icons::checkbox(icon_set, Status::Open);
    let prefix = INDENT + text::width(checkbox) + 1;
    let room = width.saturating_sub(prefix + 1);
    let before = text::tail(editor.before_cursor(), room);
    let shown_start = editor.before_cursor().len() - before.len();
    let shown = text::fit(&editor.text()[shown_start..], room + 1);
    let line = Line::from(vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(checkbox, Style::new().fg(theme.accent)),
        Span::raw(" "),
        Span::styled(shown, Style::new().fg(theme.bright)),
    ]);
    (line, Kind::Editing { cursor_col: prefix + text::width(before) })
}
