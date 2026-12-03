//! The list pane: title, section headers and task rows, with inline title editing.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use super::{icons, selection_style, text, UiState};
use crate::app::{App, Focus, Mode, Row, Target};
use crate::config::Icons;
use crate::domain::rules::progress;
use crate::domain::sections::SectionKey;
use crate::domain::sidebar::Place;
use crate::domain::task::{Kind as TaskKind, ListId, Status, Task};
use crate::theme::{list_color, Theme};
use crate::view::{appointment_time, details, shows_notes, today_star, DetailKind};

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
    let height = body.height as usize;

    let selected = app.selected_row_index();
    let list_focused = app.focus() == Focus::List;
    let (editing_existing, new_row) = match app.mode() {
        Mode::EditTitle(editor, Target::Existing(id)) => (Some((*id, editor)), None),
        Mode::EditTitle(editor, Target::New { above }) => (None, Some((*above, editor))),
        _ => (None, None),
    };
    // Precompute help lines only when editing a line (at most 3 lines).
    let help_lines: Vec<Line<'static>> = if new_row.is_some() || editing_existing.is_some() {
        app.line_help()
            .map(|help| {
                let indent = INDENT + text::width(icons::checkbox(icon_set, Status::Open)) + 1;
                super::help_lines(theme, &help, indent, width, 3)
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // Pass 1: lay out slots with zero string/Span allocations to compute scroll offset.
    let rows = &app.view().rows;
    let mut slots: Vec<Slot> = Vec::with_capacity(rows.len() + 8);
    let mut focus_line: Option<usize> = None;
    let push_typed_slots = |slots: &mut Vec<Slot>, focus_line: &mut Option<usize>| {
        if focus_line.is_none() {
            *focus_line = Some(slots.len());
        }
        slots.push(Slot::TypedRow);
        for h in 0..help_lines.len() {
            slots.push(Slot::Help(h));
        }
    };
    for (i, row) in rows.iter().enumerate() {
        let is_selected = Some(i) == selected;
        let highlight = is_selected && list_focused && new_row.is_none();
        if is_selected && new_row.is_some_and(|(above, _)| above) {
            push_typed_slots(&mut slots, &mut focus_line);
        }
        match row {
            Row::Header(_, key) => {
                // Breathing room after a section's tasks; consecutive empty days stay compact.
                if i > 0 && matches!(rows[i - 1], Row::Task(..)) {
                    slots.push(Slot::Blank);
                }
                let header_id = match key {
                    SectionKey::Project(id) | SectionKey::Heading(id) => Some(*id),
                    _ => None,
                };
                if let (Some((id, _)), Some(hid)) = (editing_existing, header_id)
                    && id == hid
                {
                    if focus_line.is_none() {
                        focus_line = Some(slots.len());
                    }
                    slots.push(Slot::EditHeader);
                } else {
                    if highlight && focus_line.is_none() {
                        focus_line = Some(slots.len());
                    }
                    slots.push(Slot::Header(i, highlight));
                }
            }
            Row::Task(task, _) => {
                if editing_existing.is_some_and(|(id, _)| id == task.id) {
                    push_typed_slots(&mut slots, &mut focus_line);
                } else {
                    if highlight && focus_line.is_none() {
                        focus_line = Some(slots.len());
                    }
                    slots.push(Slot::Task(i, highlight));
                }
            }
            Row::Info(_) => slots.push(Slot::Info(i)),
            Row::Empty(_) => {
                if new_row.is_none() {
                    slots.push(Slot::Empty(i));
                }
            }
        }
        if is_selected && new_row.is_some_and(|(above, _)| !above) {
            push_typed_slots(&mut slots, &mut focus_line);
        }
    }
    if selected.is_none() && new_row.is_some() {
        push_typed_slots(&mut slots, &mut focus_line);
    }

    if let Some(s) = focus_line {
        // The lines under a new to-do stay in view with it.
        let last = s + slots[s + 1..].iter().take_while(|slot| matches!(slot, Slot::Help(_))).count();
        if s < state.list_offset {
            state.list_offset = s;
        } else if last >= state.list_offset + height {
            state.list_offset = (last + 1).saturating_sub(height).min(s);
        }
    }
    state.list_offset = state.list_offset.min(slots.len().saturating_sub(height));

    // Pass 2: render only the rows visible in the viewport.
    let active_editor = new_row.map(|(_, e)| e).or_else(|| editing_existing.map(|(_, e)| e));
    let mut line_spans: Option<Vec<(std::ops::Range<usize>, crate::domain::title::SpanKind)>> = None;
    for (i, slot) in slots.iter().skip(state.list_offset).take(height).enumerate() {
        let rect = Rect::new(body.x, body.y + i as u16, body.width, 1);
        let (line, kind) = match *slot {
            Slot::Blank => (Line::raw(""), Kind::Plain),
            Slot::EditHeader => {
                let editor = active_editor.expect("editing header");
                editing_line(theme, icon_set, editor, width, &[])
            }
            Slot::TypedRow => {
                let editor = active_editor.expect("editing row");
                let spans = line_spans.get_or_insert_with(|| app.line_spans());
                editing_line(theme, icon_set, editor, width, spans)
            }
            Slot::Help(h) => (help_lines[h].clone(), Kind::Help),
            Slot::Header(idx, highlight) => {
                let Row::Header(title, key) = &rows[idx] else { continue };
                (header_line(app, theme, icon_set, title, key, width), if highlight { Kind::Selected } else { Kind::Plain })
            }
            Slot::Task(idx, highlight) => {
                let Row::Task(task, key) = &rows[idx] else { continue };
                (task_line(app, theme, icon_set, task, key, width), if highlight { Kind::Selected } else { Kind::Plain })
            }
            Slot::Info(idx) => {
                let Row::Info(text) = &rows[idx] else { continue };
                (
                    Line::styled(format!("{}{text}", " ".repeat(INDENT + 2)), Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC)),
                    Kind::Plain,
                )
            }
            Slot::Empty(idx) => {
                let Row::Empty(message) = &rows[idx] else { continue };
                (
                    Line::styled(
                        format!("{}{message}{}", " ".repeat(INDENT + 2), empty_keys(app.place(), message)),
                        Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC),
                    ),
                    Kind::Plain,
                )
            }
        };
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

/// Lightweight virtual slot for one display line before rendering the visible slice.
#[derive(Clone, Copy)]
enum Slot {
    Blank,
    Header(usize, bool),
    EditHeader,
    Task(usize, bool),
    TypedRow,
    Help(usize),
    Info(usize),
    Empty(usize),
}

/// The keys that fill an empty project or area, after the core's words for it.
fn empty_keys(place: Place, message: &str) -> &'static str {
    if message != crate::view::empty_message(place) {
        return "";
    }
    match place {
        Place::Project(_) => " — press n to add one",
        Place::Area(_) => " — n adds a to-do, P a project",
        Place::List(_) => "",
    }
}

fn header_line(app: &App, theme: &Theme, icon_set: Icons, title: &str, key: &SectionKey, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ".repeat(INDENT))];
    let mut used = INDENT;
    let mut title_style = Style::new().fg(theme.bright).add_modifier(Modifier::BOLD);
    let glyph = match key {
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

    // Today items carry a star outside the Today list.
    if today_star(task, app.place(), app.ctx()) {
        let (glyph, color) = (icons::list(icon_set, ListId::Today), theme.yellow);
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

    let notes = if shows_notes(task) { icons::notes(icon_set) } else { "" };
    let before_meta = used + if notes.is_empty() { 0 } else { text::width(notes) + 1 };
    // The title keeps its room (up to a third of the row); when that's short, whole details give
    // way, the least telling first, never a word cut in two.
    let title_room = text::width(&task.title).min(width / 3);
    let mut parts = meta_parts(app, task, key);
    let parts_width = |parts: &[(DetailKind, Span<'static>)]| -> usize {
        parts.iter().map(|(_, s)| text::width(&s.content)).sum::<usize>() + parts.len().saturating_sub(1) * 2
    };
    while !parts.is_empty() && before_meta + title_room + parts_width(&parts) + 2 > width {
        let least = (0..parts.len()).min_by_key(|&i| detail_weight(parts[i].0)).unwrap_or(0);
        parts.remove(least);
    }
    let meta_width = parts_width(&parts);
    let mut meta: Vec<Span<'static>> = Vec::new();
    for (_, span) in parts {
        if !meta.is_empty() {
            meta.push(Span::raw("  "));
        }
        meta.push(span);
    }
    let reserved = before_meta + if meta.is_empty() { 0 } else { meta_width + 2 };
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

/// Which details stay longest when a row is short (higher stays).
fn detail_weight(kind: DetailKind) -> u8 {
    match kind {
        DetailKind::Where => 0,
        DetailKind::Tags => 1,
        DetailKind::Checklist => 2,
        DetailKind::Repeat => 3,
        DetailKind::Reminder => 4,
        DetailKind::Deadline => 5,
        DetailKind::Due => 6,
    }
}

/// Right-aligned details, each in its own color: the core's parts with their glyphs.
fn meta_parts(app: &App, task: &Task, key: &SectionKey) -> Vec<(DetailKind, Span<'static>)> {
    let theme = app.theme();
    let icon_set = app.config().icons;
    let parts = details(task, app.place(), key, app.world(), app.ctx(), app.offset());
    let mut spans: Vec<(DetailKind, Span<'static>)> = Vec::new();
    for part in parts {
        let glyph = match part.kind {
            DetailKind::Checklist => Some(icons::checklist(icon_set)),
            DetailKind::Repeat => Some(icons::repeat(icon_set)),
            DetailKind::Reminder => Some(icons::bell(icon_set)),
            DetailKind::Deadline | DetailKind::Due => Some(icons::flag(icon_set)),
            DetailKind::Tags | DetailKind::Where => None,
        };
        let text = match (glyph, part.text.is_empty()) {
            (Some(glyph), true) => glyph.to_string(),
            (Some(glyph), false) => format!("{glyph} {}", part.text),
            (None, _) => part.text,
        };
        let style = match part.kind {
            DetailKind::Reminder => Style::new().fg(theme.yellow),
            DetailKind::Due => Style::new().fg(theme.red),
            _ => Style::new().fg(theme.dim),
        };
        spans.push((part.kind, Span::styled(text, style)));
    }
    spans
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
