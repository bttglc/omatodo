//! Quick entry: the card it shows, as data (for the Omarchy overlay) and drawn in the terminal.

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;
use serde::Serialize;

use super::{help_lines, recognized, text};
use crate::capture::Quick;
use crate::domain::day::Day;
use crate::theme::Theme;

const TITLE: &str = "New to-do";
/// The meaning, names or legend under the line wrap over at most this many rows on the card.
const CARD_LINES: usize = 3;

/// A run of text in one color. `color` is `#rrggbb`, or `None` for the surface's own text color
/// (a theme without exact colors).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    pub text: String,
    pub color: Option<String>,
    pub bold: bool,
}

/// How a quick-entry session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Done {
    Saved,
    Closed,
}

/// Everything the quick-entry card shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub title: String,
    /// The whole typed line.
    pub text: String,
    /// The cursor, in UTF-16 code units into `text` (what QML strings count).
    pub cursor: usize,
    /// `text` split by recognized parts, colored.
    pub pieces: Vec<Piece>,
    /// The meaning, the names a marker can take, the legend or the question, wrapped.
    pub lines: Vec<Vec<Piece>>,
    /// What the keys do now.
    pub keys: String,
    pub done: Option<Done>,
}

fn keys(asking: bool) -> &'static str {
    if asking { "Enter creates · Esc back to the line" } else { "Enter adds · Esc closes" }
}

fn hex(color: Option<Color>) -> Option<String> {
    match color {
        Some(Color::Rgb(r, g, b)) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => None,
    }
}

fn pieces(spans: &[Span<'_>]) -> Vec<Piece> {
    spans
        .iter()
        .filter(|span| !span.content.is_empty())
        .map(|span| Piece {
            text: span.content.to_string(),
            color: hex(span.style.fg),
            bold: span.style.add_modifier.contains(Modifier::BOLD),
        })
        .collect()
}

/// The card for `quick` now; `width` is the room, in columns, the lines under the input wrap to.
pub fn card(quick: &Quick, theme: &Theme, today: Day, width: usize) -> Card {
    let text = quick.editor.text().to_string();
    let input = recognized(theme, &text, 0, &quick.spans(today), Style::new().fg(theme.bright));
    let lines = help_lines(theme, &quick.help(today), 0, width, CARD_LINES).iter().map(|line| pieces(&line.spans)).collect();
    Card {
        title: TITLE.to_string(),
        cursor: quick.editor.before_cursor().encode_utf16().count(),
        pieces: pieces(&input),
        text,
        lines,
        keys: keys(quick.asking).to_string(),
        done: None,
    }
}

/// The quick-entry window: a title line, the input, and where the to-do will go.
pub fn draw_quick(frame: &mut Frame, quick: &Quick, theme: &Theme, today: Day) {
    let area = frame.area();
    if area.height < 3 || area.width < 10 {
        return;
    }
    let title = Line::from(Span::styled(format!(" {TITLE}"), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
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
        frame.render_widget(
            Paragraph::new(Line::styled(format!("   {}", keys(quick.asking)), Style::new().fg(theme.dim))),
            Rect::new(area.x, keys_row, area.width, 1),
        );
    }
}
