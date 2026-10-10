//! Rendering. Reads the app state; never mutates it (scroll position lives in `UiState`).

mod icons;
pub mod list;
mod overlay;
mod sidebar;
mod text;

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::app::{App, ClickTarget, Mode};
use crate::domain::sidebar::Place;
use crate::domain::parse::{parse_when, parse_when_time};
use crate::theme::Theme;

const SIDEBAR_WIDTH: u16 = 24;
/// Below this many columns the sidebar is hidden.
const SIDEBAR_MIN_TOTAL: u16 = 60;

/// Rendering state that outlives a frame: scroll position, plus where things were drawn so
/// mouse clicks can be mapped back to lists, rows and checkboxes.
#[derive(Debug, Default)]
pub struct UiState {
    pub list_offset: usize,
    sidebar_offset: usize,
    sidebar: Option<Rect>,
    sidebar_rows: Vec<(u16, Place)>,
    list_rows: Vec<RowHit>,
}

#[derive(Debug, Clone, Copy)]
struct RowHit {
    y: u16,
    x_start: u16,
    x_end: u16,
    row: usize,
    /// Columns of the checkbox (start inclusive, end exclusive), for task rows.
    checkbox: Option<(u16, u16)>,
}

impl UiState {
    pub fn hit(&self, x: u16, y: u16) -> Option<ClickTarget> {
        if let Some(&(_, place)) = self.sidebar_rows.iter().find(|(row_y, _)| *row_y == y)
            && self.over_sidebar(x, y)
        {
            return Some(ClickTarget::Place(place));
        }
        let hit = self.list_rows.iter().find(|h| h.y == y && (h.x_start..h.x_end).contains(&x))?;
        let checkbox = hit.checkbox.is_some_and(|(a, b)| (a..b).contains(&x));
        Some(ClickTarget::Row { row: hit.row, checkbox })
    }

    pub fn over_sidebar(&self, x: u16, y: u16) -> bool {
        self.sidebar.is_some_and(|r| r.contains((x, y).into()))
    }

    fn record_list_row(&mut self, y: u16, x_start: u16, x_end: u16, row: usize, checkbox: Option<(u16, u16)>) {
        self.list_rows.push(RowHit { y, x_start, x_end, row, checkbox });
    }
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
    state.sidebar = None;
    state.sidebar_rows.clear();
    state.list_rows.clear();
    let main = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let status = Rect::new(area.x, area.bottom() - 1, area.width, 1);

    let show_sidebar = area.width >= SIDEBAR_MIN_TOTAL && main.height > 0;
    let list_area = if show_sidebar {
        let sidebar_area = Rect::new(main.x, main.y, SIDEBAR_WIDTH, main.height);
        state.sidebar = Some(sidebar_area);
        sidebar::draw(frame, sidebar_area, app, &mut state.sidebar_offset, &mut state.sidebar_rows);
        Rect::new(main.x + SIDEBAR_WIDTH + 1, main.y + 1, main.width - SIDEBAR_WIDTH - 1, main.height.saturating_sub(1))
    } else {
        Rect::new(main.x, main.y + 1.min(main.height), main.width, main.height.saturating_sub(1))
    };
    list::draw(frame, list_area, app, state, !show_sidebar);
    status_bar(frame, status, app);

    match app.mode() {
        Mode::Help => overlay::help(frame, main, app.theme()),
        Mode::EditNotes(editor, id) => {
            let title = app.tasks().iter().find(|t| t.id == *id).map_or("", |t| t.title.as_str());
            overlay::notes(frame, main, app.theme(), title, editor);
        }
        Mode::Move(picker, _) | Mode::TagPick(picker) | Mode::Search(picker) => {
            overlay::picker(frame, main, app.theme(), picker)
        }
        Mode::Checklist(state) => overlay::checklist(frame, main, app, state),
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
    let input = Line::from(vec![
        Span::styled(" › ", Style::new().fg(theme.accent)),
        Span::styled(quick.editor.text()[shown_from..].to_string(), Style::new().fg(theme.bright)),
    ]);
    frame.render_widget(Paragraph::new(input), Rect::new(area.x, area.y + 1, area.width, 1));
    let cursor = 3 + text::width(before) as u16;
    frame.set_cursor_position((area.x + cursor.min(area.width - 1), area.y + 1));
    let preview = if quick.editor.text().trim().is_empty() {
        "   Enter saves to the Inbox · end with a date to schedule (tomorrow, fri 9am) · Esc closes".to_string()
    } else {
        format!("   {}", quick.preview(today))
    };
    frame.render_widget(
        Paragraph::new(Line::styled(preview, Style::new().fg(theme.dim))),
        Rect::new(area.x, area.y + 2, area.width, 1),
    );
}

fn status_bar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let label = |text: &'static str| Span::styled(text, Style::new().fg(theme.accent).add_modifier(Modifier::BOLD));
    let dim = |text: String| Span::styled(text, Style::new().fg(theme.dim));
    let width = area.width as usize;

    let mut spans = vec![Span::raw(" ")];
    let mut cursor: Option<usize> = None;
    match app.mode() {
        Mode::When(editor, _) | Mode::Deadline(editor, _) => {
            let name = if matches!(app.mode(), Mode::When(..)) { "When › " } else { "Deadline › " };
            spans.push(label(name));
            let shown = text::tail(editor.before_cursor(), width / 2);
            cursor = Some(1 + text::width(name) + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            if !editor.text().trim().is_empty() {
                // Same parser as Enter: the When prompt takes a reminder time, a deadline doesn't.
                let parsed = if matches!(app.mode(), Mode::When(..)) {
                    parse_when_time(editor.text(), app.ctx().today, app.config().date_order)
                } else {
                    parse_when(editor.text(), app.ctx().today, app.config().date_order).map(|when| (when, None))
                };
                match parsed {
                    Ok(scheduled) => spans.push(Span::styled(
                        format!("   → {}", crate::capture::describe(Some(scheduled))),
                        Style::new().fg(theme.green),
                    )),
                    Err(_) => spans.push(Span::styled("   ?", Style::new().fg(theme.dim))),
                }
            }
        }
        Mode::Repeat(editor, _) => {
            spans.push(label("Repeat › "));
            let shown = text::tail(editor.before_cursor(), width / 2);
            cursor = Some(1 + text::width("Repeat › ") + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            match crate::domain::repeat::parse_rule(editor.text()) {
                Ok(Some(rule)) => spans.push(Span::styled(
                    format!("   → {}", crate::domain::repeat::describe(&rule)),
                    Style::new().fg(theme.green),
                )),
                Ok(None) => spans.push(Span::styled("   → stop repeating", Style::new().fg(theme.dim))),
                Err(_) => spans.push(Span::styled("   daily · every 2 weeks · every mon,thu · after 3 days", Style::new().fg(theme.dim))),
            }
        }
        Mode::Prompt(kind, editor) => {
            let name = format!("{} › ", kind.label());
            spans.push(Span::styled(name.clone(), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
            let shown = text::tail(editor.before_cursor(), width.saturating_sub(name.len() + 4));
            cursor = Some(1 + text::width(&name) + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
        }
        Mode::Filter(editor) => {
            spans.push(label("/"));
            let shown = text::tail(editor.before_cursor(), width.saturating_sub(4));
            cursor = Some(2 + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
        }
        mode => {
            let (name, hint) = match mode {
                Mode::EditTitle(..) => ("EDIT", "Enter save · Esc cancel"),
                Mode::EditNotes(..) => ("NOTES", "Ctrl-S save · Esc Esc discard"),
                Mode::Confirm(_) => ("CONFIRM", "y yes · any other key no"),
                Mode::Help => ("HELP", "any key closes"),
                Mode::Move(..) => ("MOVE", "type to filter · ↑↓ choose · Enter move · Esc cancel"),
                Mode::TagPick(..) => ("TAG", "type to filter · ↑↓ choose · Enter filter · Esc cancel"),
                Mode::Search(..) => ("SEARCH", "type to search titles and notes · ↑↓ choose · Enter go · Esc cancel"),
                Mode::Checklist(..) => ("CHECKLIST", "n add · x check · i edit · d delete · J/K move · Esc close"),
                _ => ("", "n new · x done · t today · e evening · w when · ? help"),
            };
            if !name.is_empty() {
                spans.push(label(name));
                spans.push(Span::raw("  "));
            }
            match app.status() {
                Some(message) => spans.push(Span::styled(message.to_string(), Style::new().fg(theme.yellow))),
                None => spans.push(dim(hint.to_string())),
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
