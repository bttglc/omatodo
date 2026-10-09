//! Rendering. Reads the app state; never mutates it (scroll position lives in `UiState`).

mod icons;
mod list;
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
use crate::domain::when::When;
use crate::theme::Theme;

const SIDEBAR_WIDTH: u16 = 24;
/// Below this many columns the sidebar is hidden.
const SIDEBAR_MIN_TOTAL: u16 = 60;

#[derive(Debug, Default)]
pub struct UiState {
    pub list_offset: usize,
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
        sidebar::draw(frame, Rect::new(main.x, main.y, SIDEBAR_WIDTH, main.height), app);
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
        _ => {}
    }
}

fn describe(when: When) -> String {
    match when {
        When::Today => "Today".to_string(),
        When::Evening => "This Evening".to_string(),
        When::Date(d) => d.format("%a, %b %-d").to_string(),
        When::Anytime => "Anytime".to_string(),
        When::Someday => "Someday".to_string(),
        When::Inbox => "Inbox".to_string(),
    }
}

fn status_bar(frame: &mut Frame, area: Rect, app: &App) {
    let theme = app.theme();
    let label = |text: &'static str| Span::styled(text, Style::new().fg(theme.accent).add_modifier(Modifier::BOLD));
    let dim = |text: String| Span::styled(text, Style::new().fg(theme.dim));
    let width = area.width as usize;

    let mut spans = vec![Span::raw(" ")];
    let mut cursor: Option<usize> = None;
    match app.mode() {
        Mode::When(editor, _) => {
            spans.push(label("When › "));
            let shown = text::tail(editor.before_cursor(), width / 2);
            cursor = Some(1 + text::width("When › ") + text::width(shown));
            spans.push(Span::styled(shown.to_string(), Style::new().fg(theme.bright)));
            if !editor.text().trim().is_empty() {
                match parse_when(editor.text(), app.ctx().today) {
                    Ok(when) => spans.push(Span::styled(format!("   → {}", describe(when)), Style::new().fg(theme.green))),
                    Err(_) => spans.push(Span::styled("   ?", Style::new().fg(theme.dim))),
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
                Mode::EditTitle(..) => ("EDIT", "Enter save · Esc cancel"),
                Mode::EditNotes(..) => ("NOTES", "Ctrl-S save · Esc cancel"),
                Mode::Confirm(_) => ("CONFIRM", "y yes · any other key no"),
                Mode::Help => ("HELP", "any key closes"),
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
    if let (Mode::When(..), Some(message)) = (app.mode(), app.status()) {
        spans.push(Span::styled(format!("   {message}"), Style::new().fg(theme.red)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    if let Some(col) = cursor {
        frame.set_cursor_position((area.x + (col as u16).min(area.width.saturating_sub(1)), area.y));
    }
}

#[cfg(test)]
mod tests;
