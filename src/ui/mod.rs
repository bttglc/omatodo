//! Rendering. Reads the app state; never mutates it (scroll position lives in `UiState`).

pub(crate) mod icons;
pub mod list;
mod overlay;
mod sidebar;
mod text;

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, Mode};
use crate::domain::parse::parse_when;
use crate::domain::title;
use crate::theme::Theme;

const SIDEBAR_WIDTH: u16 = 24;
/// Below this many columns the sidebar is hidden.
const SIDEBAR_MIN_TOTAL: u16 = 60;

/// Rendering state that outlives a frame: how far the list and the sidebar are scrolled.
#[derive(Debug, Default)]
pub struct UiState {
    pub list_offset: usize,
    sidebar_offset: usize,
}

pub fn selection_style(theme: &Theme) -> Style {
    match theme.selection {
        Some(bg) => Style::new().bg(bg),
        None => Style::new().add_modifier(Modifier::REVERSED),
    }
}

pub fn draw(frame: &mut Frame, app: &App, state: &mut UiState) {
    let area = frame.area();
    if area.width == 0 || area.height == 0 {
        return;
    }
    let main = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let status = Rect::new(area.x, area.bottom() - 1, area.width, 1);

    let show_sidebar = area.width >= SIDEBAR_MIN_TOTAL && main.height > 0;
    let list_area = if show_sidebar {
        let sidebar_area = Rect::new(main.x, main.y, SIDEBAR_WIDTH, main.height);
        sidebar::draw(frame, sidebar_area, app, &mut state.sidebar_offset);
        Rect::new(main.x + SIDEBAR_WIDTH + 1, main.y + 1, main.width - SIDEBAR_WIDTH - 1, main.height.saturating_sub(1))
    } else {
        Rect::new(main.x, main.y + 1.min(main.height), main.width, main.height.saturating_sub(1))
    };
    list::draw(frame, list_area, app, state, !show_sidebar);
    status_bar(frame, status, app);

    // Overlays sit over the list's pane, never over the sidebar.
    let pane = if show_sidebar {
        Rect::new(main.x + SIDEBAR_WIDTH + 1, main.y, main.width - SIDEBAR_WIDTH - 1, main.height)
    } else {
        main
    };
    match app.mode() {
        Mode::Keys(picker) => overlay::picker(frame, pane, app.theme(), picker),
        Mode::EditNotes(editor, id) => {
            let title = app.tasks().iter().find(|t| t.id == *id).map_or("", |t| t.title.as_str());
            overlay::notes(frame, pane, app.theme(), title, editor);
        }
        Mode::Move(picker, _) | Mode::TagPick(picker) | Mode::Search(picker) => {
            overlay::picker(frame, pane, app.theme(), picker)
        }
        Mode::Checklist(state) => overlay::checklist(frame, pane, app, state),
        Mode::Settings(cursor) => overlay::settings(frame, pane, app, *cursor),
        Mode::Sync(cursor) => overlay::sync(frame, pane, app, *cursor),
        Mode::SyncQuestion(question) => overlay::sync_question(frame, pane, app, question),
        Mode::HolidayPrompt => overlay::holiday_prompt(frame, pane, app.theme()),
        Mode::Countries(picker) | Mode::Links(picker) => overlay::picker(frame, pane, app.theme(), picker),
        _ => {}
    }
}

/// The quick-entry window: a title line, the input, and where the to-do will go.
pub fn draw_quick(frame: &mut Frame, quick: &crate::capture::Quick, theme: &Theme, today: crate::domain::day::Day) {
    let area = frame.area();
    if area.height < 3 || area.width < 10 {
        return;
    }
    let title = Line::from(Span::styled(" New to-do", Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
    frame.render_widget(Paragraph::new(title), Rect::new(area.x, area.y, area.width, 1));
    // Scroll sideways so the text before the cursor stays in view.
    let room = (area.width as usize).saturating_sub(4);
    let before = text::tail(quick.editor.before_cursor(), room);
    let shown_from = quick.editor.before_cursor().len() - before.len();
    let mut input = vec![Span::styled(" › ", Style::new().fg(theme.accent))];
    let shown = &quick.editor.text()[shown_from..];
    input.extend(recognized(theme, shown, shown_from, &quick.spans(today), Style::new().fg(theme.bright)));
    let input = Line::from(input);
    frame.render_widget(Paragraph::new(input), Rect::new(area.x, area.y + 1, area.width, 1));
    let cursor = 3 + text::width(before) as u16;
    frame.set_cursor_position((area.x + cursor.min(area.width - 1), area.y + 1));
    // The line under the input wraps over the rows left; the last row says the keys.
    let keys_row = area.bottom() - 1;
    let room = keys_row.saturating_sub(area.y + 2).max(1) as usize;
    for (i, line) in help_lines(theme, &quick.help(today), 3, area.width as usize, room).into_iter().enumerate() {
        frame.render_widget(Paragraph::new(line), Rect::new(area.x, area.y + 2 + i as u16, area.width, 1));
    }
    if keys_row > area.y + 2 {
        let keys = if quick.asking { "Enter creates · Esc back to the line" } else { "Enter adds · Esc closes" };
        frame.render_widget(
            Paragraph::new(Line::styled(format!("   {keys}"), Style::new().fg(theme.dim))),
            Rect::new(area.x, keys_row, area.width, 1),
        );
    }
}

/// `text` (which starts at byte `offset` of the typed line) split into styled pieces: recognized
/// projects and areas in the accent color, tags in magenta, the schedule in green.
pub(crate) fn recognized(theme: &Theme, text: &str, offset: usize, spans: &[(std::ops::Range<usize>, title::SpanKind)], base: Style) -> Vec<Span<'static>> {
    let style_at = |at: usize| {
        spans.iter().find(|(range, _)| range.contains(&at)).map_or(base, |(_, kind)| match kind {
            title::SpanKind::Project | title::SpanKind::Area => base.fg(theme.accent),
            title::SpanKind::Tag => base.fg(theme.magenta),
            title::SpanKind::Schedule => base.fg(theme.green),
        })
    };
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut piece = String::new();
    let mut piece_style = base;
    for (i, c) in text.char_indices() {
        let style = style_at(offset + i);
        if style != piece_style && !piece.is_empty() {
            out.push(Span::styled(std::mem::take(&mut piece), piece_style));
        }
        piece_style = style;
        piece.push(c);
    }
    if !piece.is_empty() {
        out.push(Span::styled(piece, piece_style));
    }
    out
}

/// The keys that matter where you are: the sidebar, a list, a project or an area.
fn normal_keys(app: &App) -> &'static str {
    use crate::app::Focus;
    use crate::domain::sidebar::Place;
    use crate::domain::task::ListId;
    if app.focus() == Focus::Sidebar {
        return "Enter open · P project · A area · i rename · d delete · l list";
    }
    match app.place() {
        Place::List(ListId::Inbox) => "n new · m move · t today · w when · x done · ? help",
        Place::List(ListId::Logbook) => "x reopen · d trash · L log now · ? help",
        Place::List(ListId::Trash) => "r restore · E empty · ? help",
        Place::List(_) => "n new · x done · t today · w when · ? help",
        Place::Project(_) => "n new · H heading · x done · w when · m move · ? help",
        Place::Area(_) => "n new · P project · x done · m move · ? help",
    }
}

/// A prompt's label, counting the to-dos it acts on when several are marked: `When (3 to-dos) › `.
fn prompt_label(app: &App, name: &str) -> String {
    match app.marked().len() {
        0 | 1 => format!("{name} › "),
        n => format!("{name} ({n} to-dos) › "),
    }
}

/// When a to-do is scheduled now, in plain words (`Inbox`, `Today`, `Sat, Oct 10 at 09:00`).
fn current_when(app: &App, id: i64) -> Option<String> {
    use crate::domain::task::Start;
    use crate::domain::when::When;
    let task = app.world().task(id)?;
    let today = app.ctx().today;
    let when = match (task.start, task.start_date) {
        (Start::Inbox, _) => When::Inbox,
        (Start::Later, None) => When::Someday,
        (Start::Anytime, None) => When::Anytime,
        (_, Some(day)) if day <= today && task.start == Start::Anytime => When::Today,
        (_, Some(day)) => When::Date(day),
    };
    let repeat = current_rule(app, id);
    Some(crate::capture::describe(&title::Schedule { when: Some(when), time: task.reminder, deadline: None, repeat }, today))
}

fn current_deadline(app: &App, id: i64) -> Option<String> {
    let deadline = app.world().task(id)?.deadline?;
    Some(crate::capture::describe(&title::Schedule { deadline: Some(deadline), ..title::Schedule::default() }, app.ctx().today))
}

/// The repeat rule a to-do follows (its own, as a template, or its template's).
fn current_rule(app: &App, id: i64) -> Option<crate::domain::repeat::Rule> {
    let task = app.world().task(id)?;
    let template = if task.is_template() { task } else { app.world().task(task.repeat_template?)? };
    crate::domain::repeat::parse_rule(template.repeat_rule.as_deref()?).ok().flatten()
}

fn current_repeat(app: &App, id: i64) -> Option<String> {
    current_rule(app, id).map(|rule| crate::domain::repeat::describe(&rule))
}

/// The line under a to-do being typed, indented by `indent` columns and wrapped over at most
/// `max_lines`: the meaning in green, the question before creating something in yellow and bold, a
/// hint or the legend dim.
pub(crate) fn help_lines(theme: &Theme, help: &title::Help, indent: usize, width: usize, max_lines: usize) -> Vec<Line<'static>> {
    let style = match help {
        title::Help::Meaning(_) => Style::new().fg(theme.green),
        // The question also stands out without relying on the theme's yellow.
        title::Help::Question(_) => Style::new().fg(theme.yellow).add_modifier(Modifier::BOLD),
        _ => Style::new().fg(theme.dim),
    };
    let room = width.saturating_sub(indent).max(1);
    // A wrapped line never starts with a separator: "·  \"quotes\" keep text" → "\"quotes\" keep text".
    let mut lines: Vec<String> = text::wrap_text(help.text(), room)
        .into_iter()
        .enumerate()
        .map(|(i, line)| if i == 0 { line } else { line.trim_start().trim_start_matches('·').trim_start().to_string() })
        .collect();
    if lines.len() > max_lines.max(1) {
        lines.truncate(max_lines.max(1));
        let last = lines.pop().unwrap_or_default();
        lines.push(text::fit(&format!("{last} …"), room));
    }
    lines.into_iter().map(|line| Line::from(vec![Span::raw(" ".repeat(indent)), Span::styled(line, style)])).collect()
}

fn status_bar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let label = |text: &'static str| Span::styled(text, Style::new().fg(theme.accent).add_modifier(Modifier::BOLD));
    let dim = |text: String| Span::styled(text, Style::new().fg(theme.dim));
    let width = area.width as usize;

    let mut spans = vec![Span::raw(" ")];
    let mut cursor: Option<usize> = None;
    match app.mode() {
        Mode::When(editor, id) | Mode::Deadline(editor, id) => {
            let when = matches!(app.mode(), Mode::When(..));
            let name = prompt_label(app, if when { "When" } else { "Deadline" });
            spans.push(Span::styled(name.clone(), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
            let shown = text::tail(editor.before_cursor(), width / 2);
            cursor = Some(1 + text::width(&name) + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            if editor.text().trim().is_empty() {
                // Nothing typed yet: what can be typed, and what the to-do has now.
                let (examples, now) = if when {
                    ("tomorrow · fri 9am · every monday · someday · anytime", current_when(app, *id))
                } else {
                    ("fri · oct 20 · in 3 days · none removes", current_deadline(app, *id))
                };
                spans.push(dim(format!("   {examples}")));
                if let Some(now) = now {
                    spans.push(dim(format!(" · now {now}")));
                }
            } else {
                // Same parser as Enter: the When prompt takes a reminder time, a deadline doesn't.
                let parsed = if matches!(app.mode(), Mode::When(..)) {
                    title::schedule(editor.text(), app.ctx().today, app.config().date_order)
                } else {
                    parse_when(editor.text(), app.ctx().today, app.config().date_order)
                        .map(|when| title::Schedule { when: Some(when), ..title::Schedule::default() })
                };
                match parsed {
                    Ok(schedule) => spans.push(Span::styled(
                        format!("   → {}", crate::capture::describe(&schedule, app.ctx().today)),
                        Style::new().fg(theme.green),
                    )),
                    Err(_) => spans.push(Span::styled("   ?", Style::new().fg(theme.dim))),
                }
            }
        }
        Mode::Repeat(editor, id) => {
            let name = prompt_label(app, "Repeat");
            spans.push(Span::styled(name.clone(), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
            let shown = text::tail(editor.before_cursor(), width / 2);
            cursor = Some(1 + text::width(&name) + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            const EXAMPLES: &str = "   daily · weekdays · every mon,thu · every 2 weeks · after 3 days";
            match (crate::domain::repeat::parse_rule(editor.text()), current_repeat(app, *id)) {
                (Ok(Some(rule)), _) => spans.push(Span::styled(
                    format!("   → {}", crate::domain::repeat::describe(&rule)),
                    Style::new().fg(theme.green),
                )),
                // Empty: for one that repeats, Enter stops it; otherwise show what can be typed.
                (Ok(None), Some(now)) => spans.push(dim(format!("   now {now} · empty stops"))),
                (Ok(None), None) | (Err(_), _) => spans.push(dim(EXAMPLES.to_string())),
            }
        }
        Mode::Prompt(kind, editor) => {
            let name = match kind {
                crate::app::PromptKind::Tags(_) => prompt_label(app, kind.label()),
                _ => format!("{} › ", kind.label()),
            };
            spans.push(Span::styled(name.clone(), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
            // A passphrase is never shown: one dot per character.
            let dots = "•".repeat(editor.before_cursor().chars().count());
            let shown = if kind.is_secret() { dots.as_str() } else { text::tail(editor.before_cursor(), width.saturating_sub(name.len() + 4)) };
            cursor = Some(1 + text::width(&name) + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            if *kind == crate::app::PromptKind::SyncFolder {
                spans.push(dim("   the folder your sync tool keeps (Syncthing, Nextcloud…) · Tab completes".to_string()));
            }
            if let crate::app::PromptKind::Tags(_) = kind {
                // The tags there are that fit the word being typed, so they needn't be remembered.
                let typed: Vec<String> = editor.text().split(',').map(|t| t.trim().to_lowercase()).collect();
                let word = typed.last().cloned().unwrap_or_default();
                let others: Vec<&str> = app
                    .world()
                    .tags
                    .iter()
                    .map(|t| t.title.as_str())
                    .filter(|t| !typed[..typed.len().saturating_sub(1)].contains(&t.to_lowercase()))
                    .filter(|t| t.to_lowercase().starts_with(&word) && t.to_lowercase() != word)
                    .collect();
                if !others.is_empty() {
                    let more = if others.len() > 6 { " · …" } else { "" };
                    spans.push(dim(format!("   {}{more}", others[..others.len().min(6)].join(" · "))));
                }
            }
        }
        Mode::Filter(editor) => {
            spans.push(label("/"));
            let shown = text::tail(editor.before_cursor(), width.saturating_sub(4));
            cursor = Some(2 + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
        }
        mode => {
            let (name, hint) = match mode {
                Mode::EditTitle(_, crate::app::Target::New { .. }) if app.asking() => ("NEW", "Enter creates · Esc back to the line"),
                Mode::EditTitle(_, crate::app::Target::New { .. }) => ("NEW", "Enter save · Esc cancel · Tab completes +project %area #tag"),
                Mode::EditTitle(..) if app.asking() => ("EDIT", "Enter creates · Esc back to the line"),
                Mode::EditTitle(..) if app.typing_line() => ("EDIT", "Enter save · Esc cancel · Tab completes +project %area #tag"),
                Mode::EditTitle(..) => ("EDIT", "Enter save · Esc cancel"),
                Mode::EditNotes(..) => ("NOTES", "Ctrl-S save · Esc Esc discard · Ctrl-O open in $EDITOR"),
                Mode::Confirm(_) => ("CONFIRM", "y yes · any other key no"),
                Mode::Keys(..) => ("KEYS", "type to find · ↑↓ choose · Enter do it · Esc close"),
                Mode::Settings(_) => ("SETTINGS", "j/k move · h/l change · Esc close · changes are saved at once"),
                Mode::Sync(_) => ("SYNC", "j/k move · Enter choose · d remove a device · Esc close"),
                Mode::SyncQuestion(_) => ("SYNC", "press a key from the box"),
                Mode::HolidayPrompt => ("HOLIDAYS", "Enter pick a country · n not now · d don't ask again"),
                Mode::Countries(..) => ("HOLIDAYS", "type to filter · ↑↓ choose · Enter pick · Esc cancel"),
                Mode::Links(..) => ("LINKS", "type to filter · ↑↓ choose · Enter open · Esc cancel"),
                Mode::Move(..) => ("MOVE", "type to filter · ↑↓ choose · Enter move · Esc cancel"),
                Mode::TagPick(..) => ("TAG", "type to filter · ↑↓ choose · Enter filter · Esc cancel"),
                Mode::Search(..) => ("FIND", "type to find anything · ↑↓ choose · Enter go · Esc cancel"),
                Mode::Checklist(..) => ("CHECKLIST", "n add · x check · i edit · d delete · J/K move · Esc close"),
                _ => ("", if app.config().key_hints { normal_keys(app) } else { "" }),
            };
            if !name.is_empty() {
                spans.push(label(name));
                spans.push(Span::raw("  "));
            }
            match app.status() {
                Some(message) => spans.push(Span::styled(message.to_string(), Style::new().fg(theme.yellow))),
                None if name.is_empty() && !app.marked().is_empty() => spans.push(Span::styled(
                    format!("{} selected · Esc clears", app.marked().len()),
                    Style::new().fg(theme.accent),
                )),
                None if name.is_empty() && app.updated() => spans.push(Span::styled(
                    "omatodo was updated · quit (q) and reopen to use it",
                    Style::new().fg(theme.yellow).add_modifier(Modifier::BOLD),
                )),
                None => {
                    let room = width.saturating_sub(1 + if name.is_empty() { 0 } else { text::width(name) + 2 });
                    spans.push(dim(text::fit_parts(hint, room)));
                }
            }
        }
    }
    if let (Mode::When(..) | Mode::Deadline(..), Some(message)) = (app.mode(), app.status()) {
        spans.push(Span::styled(format!("   {message}"), Style::new().fg(theme.red)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    if let Some(col) = cursor {
        frame.set_cursor_position((area.x + (col as u16).min(area.width.saturating_sub(1)), area.y));
    }
}

#[cfg(test)]
mod tests;
