//! The list pane: title, section headers and task rows, with inline title editing.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::{icons, selection_style, text, UiState};
use crate::app::{App, Focus, Mode, Row, Target};
use crate::config::Icons;
use crate::domain::rules::{bucket, is_today, progress, Bucket};
use crate::domain::sections::SectionKey;
use crate::domain::sidebar::Place;
use crate::domain::task::{Kind as TaskKind, ListId, Status, Task};
use crate::theme::{list_color, Theme};

/// Columns before a row's checkbox.
const INDENT: usize = 2;

enum Kind {
    Plain,
    Selected,
    /// The row being typed into; the cursor goes `prefix + text before cursor` columns in.
    Editing { cursor_col: usize },
    /// A line under a new row: kept in view with it.
    Help,
}

/// Icon and color standing for a place.
pub fn place_icon(app: &App, place: Place) -> (&'static str, ratatui::style::Color) {
    let theme = app.theme();
    let icon_set = app.config().icons;
    match place {
        Place::List(list) => (icons::list(icon_set, list), list_color(theme, list)),
        Place::Project(id) => {
            let (done, total) = progress(app.world(), id);
            (icons::progress(icon_set, done, total), theme.accent)
        }
        Place::Area(_) => (icons::area(icon_set), theme.dim),
    }
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App, state: &mut UiState, show_list_hint: bool) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let theme = app.theme();
    let icon_set = app.config().icons;
    let place = app.place();
    let (icon, color) = place_icon(app, place);

    // Title line.
    let mut title = vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(icon, Style::new().fg(color)),
        Span::raw("  "),
        Span::styled(app.place_title(place), Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)),
    ];
    if let Place::Project(id) = place
        && let Some(area_name) = app.world().task(id).and_then(|p| app.world().area_of(p)).map(|a| a.title.clone())
    {
        title.push(Span::styled(format!("  {area_name}"), Style::new().fg(theme.dim)));
    }
    if place == Place::List(ListId::Today)
        && let Some(holiday) = app.holiday_on(app.ctx().today)
    {
        title.push(Span::styled(format!("  · {holiday}"), Style::new().fg(theme.dim)));
    }
    if let Some(tag) = app.tag_filter().and_then(|t| app.world().tag(t)) {
        title.push(Span::styled(format!("  #{}", tag.title), Style::new().fg(theme.accent)));
    }
    if !app.filter().is_empty() {
        title.push(Span::styled(format!("  /{}", app.filter()), Style::new().fg(theme.accent)));
    }
    if show_list_hint {
        title.push(Span::styled("  1-7 lists", Style::new().fg(theme.dim)));
    }
    frame.render_widget(Paragraph::new(Line::from(title)), Rect::new(area.x, area.y, area.width, 1));

    // Subtitle: a project's notes (first line).
    let mut body_top = 2u16;
    if let Place::Project(id) = place
        && let Some(note) = app.world().task(id).and_then(|p| p.notes.lines().find(|l| !l.trim().is_empty()))
        && area.height > 3
    {
        let note = text::fit(note.trim(), (area.width as usize).saturating_sub(INDENT * 2 + 3));
        let line = Line::styled(format!("{}{note}", " ".repeat(INDENT + 3)), Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC));
        frame.render_widget(Paragraph::new(line), Rect::new(area.x, area.y + 1, area.width, 1));
        body_top = 3;
    }

    let body = Rect::new(area.x, area.y + body_top.min(area.height), area.width, area.height.saturating_sub(body_top));
    if body.height == 0 {
        return;
    }
    let width = body.width as usize - 1;
    let lines = build_lines(app, theme, icon_set, width);

    let focus_line = lines.iter().position(|(_, k)| matches!(k, Kind::Selected | Kind::Editing { .. }));
    let height = body.height as usize;
    if let Some(s) = focus_line {
        // The lines under a new to-do stay in view with it.
        let last = s + lines[s + 1..].iter().take_while(|(_, k)| matches!(k, Kind::Help)).count();
        if s < state.list_offset {
            state.list_offset = s;
        } else if last >= state.list_offset + height {
            state.list_offset = (last + 1).saturating_sub(height).min(s);
        }
    }
    state.list_offset = state.list_offset.min(lines.len().saturating_sub(height));

    for (i, (line, kind)) in lines.into_iter().skip(state.list_offset).take(height).enumerate() {
        let rect = Rect::new(body.x, body.y + i as u16, body.width, 1);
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

/// Each line with its style kind.
type ListLine = (Line<'static>, Kind);

fn build_lines(app: &App, theme: &Theme, icon_set: Icons, width: usize) -> Vec<ListLine> {
    let selected = app.selected_row_index();
    let list_focused = app.focus() == Focus::List;
    let (editing_existing, new_row) = match app.mode() {
        Mode::EditTitle(editor, Target::Existing(id)) => (Some((*id, editor)), None),
        Mode::EditTitle(editor, Target::New { above }) => (None, Some((*above, editor))),
        _ => (None, None),
    };

    let mut lines = Vec::new();
    // The new row colors what it recognized, and the line under it says what that means.
    let new_spans = app.new_todo_spans();
    let push_new_row = |lines: &mut Vec<ListLine>, editor: &crate::app::editor::LineEditor| {
        lines.push(editing_line(theme, icon_set, editor, width, &new_spans));
        if let Some(help) = app.new_todo_help() {
            let indent = INDENT + text::width(icons::checkbox(icon_set, Status::Open)) + 1;
            for line in super::help_lines(theme, &help, indent, width, 3) {
                lines.push((line, Kind::Help));
            }
        }
    };

    for (i, row) in app.view().rows.iter().enumerate() {
        let is_selected = Some(i) == selected;
        let highlight = is_selected && list_focused && new_row.is_none();
        if is_selected && let Some((true, editor)) = new_row {
            push_new_row(&mut lines, editor);
        }
        match row {
            Row::Header(title, key) => {
                // Breathing room after a section's tasks; consecutive empty days stay compact.
                if i > 0 && matches!(app.view().rows[i - 1], Row::Task(..)) {
                    lines.push((Line::raw(""), Kind::Plain));
                }
                let header_id = match key {
                    SectionKey::Project(id) | SectionKey::Heading(id) => Some(*id),
                    _ => None,
                };
                if let (Some((id, editor)), Some(hid)) = (editing_existing, header_id)
                    && id == hid
                {
                    lines.push(editing_line(theme, icon_set, editor, width, &[]));
                    continue;
                }
                let kind = if highlight { Kind::Selected } else { Kind::Plain };
                lines.push((header_line(app, theme, icon_set, title, key, width), kind));
            }
            Row::Task(task, key) => {
                if let Some((id, editor)) = editing_existing
                    && id == task.id
                {
                    lines.push(editing_line(theme, icon_set, editor, width, &[]));
                } else {
                    let kind = if highlight { Kind::Selected } else { Kind::Plain };
                    lines.push((task_line(app, theme, icon_set, task, key, width), kind));
                }
            }
            Row::Info(text) => lines.push((
                Line::styled(format!("{}{text}", " ".repeat(INDENT + 2)), Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC)),
                Kind::Plain,
            )),
            Row::Empty(message) => {
                if new_row.is_none() {
                    lines.push((
                        Line::styled(
                            format!("{}{message}", " ".repeat(INDENT + 2)),
                            Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC),
                        ),
                        Kind::Plain,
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

fn header_line(app: &App, theme: &Theme, icon_set: Icons, title: &str, key: &SectionKey, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ".repeat(INDENT))];
    let mut used = INDENT;
    let mut title_style = Style::new().fg(theme.bright).add_modifier(Modifier::BOLD);
    let glyph = match key {
        SectionKey::Evening => Some((icons::evening(icon_set), theme.evening())),
        SectionKey::Project(id) => {
            let (done, total) = progress(app.world(), *id);
            Some((icons::progress(icon_set, done, total), theme.accent))
        }
        SectionKey::Area(_) => Some((icons::area(icon_set), theme.dim)),
        SectionKey::Heading(_) => {
            title_style = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
            None
        }
        _ => None,
    };
    if let Some((glyph, color)) = glyph {
        spans.push(Span::styled(glyph, Style::new().fg(color)));
        spans.push(Span::raw(" "));
        used += text::width(glyph) + 1;
    }
    let title = text::fit(title, width.saturating_sub(used));
    used += text::width(&title);
    spans.push(Span::styled(title, title_style));
    let rule = width.saturating_sub(used + 1);
    if rule > 0 {
        spans.push(Span::raw(" "));
        spans.push(Span::styled("─".repeat(rule), Style::new().fg(theme.muted)));
    }
    Line::from(spans)
}

fn task_line(app: &App, theme: &Theme, icon_set: Icons, task: &Task, key: &SectionKey, width: usize) -> Line<'static> {
    let done = task.status != Status::Open;
    let is_project = task.kind == TaskKind::Project;
    let (checkbox, checkbox_color) = if is_project {
        let (closed, total) = progress(app.world(), task.id);
        let glyph = if task.status == Status::Open { icons::progress(icon_set, closed, total) } else { icons::checkbox(icon_set, task.status) };
        (glyph, theme.accent)
    } else {
        let color = match task.status {
            Status::Open => theme.fg,
            Status::Completed => theme.accent,
            Status::Canceled => theme.dim,
        };
        (icons::checkbox(icon_set, task.status), color)
    };
    // A marked row (multi-select) carries a bar in the gutter.
    let gutter = if app.marked().contains(&task.id) {
        Span::styled(format!("▌{}", " ".repeat(INDENT - 1)), Style::new().fg(theme.accent))
    } else {
        Span::raw(" ".repeat(INDENT))
    };
    let mut spans = vec![gutter, Span::styled(checkbox, Style::new().fg(checkbox_color)), Span::raw(" ")];
    let mut used = INDENT + text::width(checkbox) + 1;

    // Today items carry a star (or a moon for This Evening) outside the Today list.
    if app.place() != Place::List(ListId::Today) && is_today(task, app.ctx()) {
        let (glyph, color) = if task.evening {
            (icons::evening(icon_set), theme.evening())
        } else {
            (icons::list(icon_set, ListId::Today), theme.yellow)
        };
        spans.push(Span::styled(glyph, Style::new().fg(color)));
        spans.push(Span::raw(" "));
        used += text::width(glyph) + 1;
    }
    // A to-do with a day and a time reads like an appointment: the time comes first.
    if let Some(time) = appointment_time(task) {
        let time = format!("{}  ", time.format("%H:%M"));
        used += text::width(&time);
        spans.push(Span::styled(time, Style::new().fg(theme.yellow)));
    }

    let meta = meta_spans(app, task, key);
    let meta_width: usize = meta.iter().map(|s| text::width(&s.content)).sum();
    let notes = if task.notes.is_empty() || is_project { "" } else { icons::notes(icon_set) };
    let reserved = used
        + if notes.is_empty() { 0 } else { text::width(notes) + 1 }
        + if meta.is_empty() { 0 } else { meta_width + 2 };
    let title = text::fit(&task.title, width.saturating_sub(reserved));
    let mut title_style = Style::new().fg(if done { theme.dim } else { theme.fg });
    if is_project && !done {
        title_style = Style::new().fg(theme.bright).add_modifier(Modifier::BOLD);
    }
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
        let gap = width.saturating_sub(used + meta_width);
        spans.push(Span::raw(" ".repeat(gap.max(1))));
        spans.extend(meta);
    }
    Line::from(spans)
}

/// The time an open to-do with a day is set for, shown before its title.
fn appointment_time(task: &Task) -> Option<chrono::NaiveTime> {
    task.reminder.filter(|_| task.start_date.is_some() && task.status == Status::Open)
}

/// "today", "tomorrow", "3 days left", "2 days ago".
pub fn relative_day(day: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    match (day - today).num_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        n if n > 1 => format!("{n} days left"),
        n => format!("{} days ago", -n),
    }
}

/// Right-aligned details, each in its own color: tags, checklist progress, deadline, then
/// where the task lives and the date its section doesn't show.
fn meta_spans(app: &App, task: &Task, key: &SectionKey) -> Vec<Span<'static>> {
    let theme = app.theme();
    let icon_set = app.config().icons;
    let world = app.world();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut push = |text: String, style: Style| {
        if text.is_empty() {
            return;
        }
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(text, style));
    };
    let dim = Style::new().fg(theme.dim);
    let tags: Vec<String> = world.tags_of(task.id).iter().map(|t| format!("#{}", t.title)).collect();
    push(tags.join(" "), dim);
    let checklist = world.checklist(task.id);
    if !checklist.is_empty() {
        let done = checklist.iter().filter(|i| i.done).count();
        push(format!("{} {done}/{}", icons::checklist(icon_set), checklist.len()), dim);
    }
    if let Some(rule) = task.repeat_rule.as_deref().and_then(|r| crate::domain::repeat::parse_rule(r).ok().flatten()) {
        let next = task.start_date.map(|d| format!(" · next {}", d.format("%a, %b %-d"))).unwrap_or_default();
        push(format!("{} {}{next}", icons::repeat(icon_set), crate::domain::repeat::describe(&rule)), dim);
        return spans;
    }
    if task.repeat_template.is_some() {
        push(icons::repeat(icon_set).to_string(), dim);
    }
    if let Some(time) = task.reminder
        && task.status == Status::Open
        && appointment_time(task).is_none()
    {
        push(format!("{} {}", icons::bell(icon_set), time.format("%H:%M")), Style::new().fg(theme.yellow));
    }
    if let Some(deadline) = task.deadline
        && task.status == Status::Open
    {
        let due = deadline <= app.ctx().today;
        let style = if due { Style::new().fg(theme.red) } else { dim };
        push(format!("{} {}", icons::flag(icon_set), relative_day(deadline, app.ctx().today)), style);
    }
    push(meta_text(app, task, key), dim);
    spans
}

/// Right-aligned detail: where the task lives (in flat lists), and the date the section doesn't show.
fn meta_text(app: &App, task: &Task, key: &SectionKey) -> String {
    let world = app.world();
    let ctx = app.ctx();
    let mut parts: Vec<String> = Vec::new();
    let place = app.place();
    let flat = matches!(place, Place::List(ListId::Today | ListId::Upcoming | ListId::Logbook | ListId::Trash));
    if flat {
        let parent = world.project_of(task).map(|p| p.title.clone()).or_else(|| world.area_of(task).map(|a| a.title.clone()));
        parts.extend(parent);
    }
    let date = match place {
        Place::List(ListId::Logbook) => task
            .stop_time
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map(|t| t.with_timezone(&chrono::Local).format("%b %-d").to_string()),
        Place::List(ListId::Upcoming) if !matches!(key, SectionKey::Day(_)) => {
            task.start_date.map(|d| d.format("%a, %b %-d").to_string())
        }
        Place::List(ListId::Today) => task.start_date.filter(|d| *d < ctx.today).map(|d| d.format("%b %-d").to_string()),
        Place::Project(_) | Place::Area(_) if task.status == Status::Open => match bucket(task, ctx) {
            Bucket::Upcoming => task.start_date.map(|d| d.format("%a, %b %-d").to_string()),
            Bucket::Someday => Some("Someday".to_string()),
            _ => None,
        },
        _ => None,
    };
    parts.extend(date);
    parts.join("  ")
}

fn editing_line(
    theme: &Theme,
    icon_set: Icons,
    editor: &crate::app::editor::LineEditor,
    width: usize,
    spans: &[(std::ops::Range<usize>, crate::domain::title::SpanKind)],
) -> (Line<'static>, Kind) {
    let checkbox = icons::checkbox(icon_set, Status::Open);
    let prefix = INDENT + text::width(checkbox) + 1;
    let room = width.saturating_sub(prefix + 1);
    let before = text::tail(editor.before_cursor(), room);
    let shown_start = editor.before_cursor().len() - before.len();
    let shown = text::fit(&editor.text()[shown_start..], room + 1);
    let mut line = vec![Span::raw(" ".repeat(INDENT)), Span::styled(checkbox, Style::new().fg(theme.accent)), Span::raw(" ")];
    line.extend(super::recognized(theme, &shown, shown_start, spans, Style::new().fg(theme.bright)));
    let line = Line::from(line);
    (line, Kind::Editing { cursor_col: prefix + text::width(before) })
}
