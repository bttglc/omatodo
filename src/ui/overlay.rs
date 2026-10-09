//! Centered pop-ups: the key reference and the notes editor.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;
use unicode_segmentation::UnicodeSegmentation;

use super::text;
use crate::app::editor::TextArea;
use crate::theme::Theme;

const HELP: &[(&str, &[(&str, &str)])] = &[
    ("Move", &[
        ("j k  ↓ ↑", "Next / previous"),
        ("g G", "Top / bottom"),
        ("h l  Tab", "Sidebar / list"),
        ("1 … 7", "Inbox … Trash"),
        ("/  Esc", "Filter / clear filter"),
    ]),
    ("When", &[
        ("t", "Today"),
        ("e", "This Evening"),
        ("w", "Pick a date (tomorrow, fri, +3d, oct 20…)"),
        ("a", "Anytime"),
        ("s", "Someday"),
        ("I", "Back to Inbox"),
    ]),
    ("Edit", &[
        ("n o Space", "New to-do below"),
        ("O", "New to-do above"),
        ("i Enter", "Edit title"),
        ("N", "Edit notes"),
        ("x", "Complete / reopen"),
        ("X", "Cancel / reopen"),
        ("J K", "Move down / up"),
        ("d  Del", "Move to Trash"),
        ("r", "Restore from Trash"),
    ]),
    ("Lists", &[
        ("L", "Log completed now"),
        ("E", "Empty Trash"),
        ("?", "This help"),
        ("q", "Quit"),
    ]),
    ("Mouse", &[
        ("Click", "Select a to-do or open a list"),
        ("Click box", "Complete / reopen"),
        ("Double-click", "Edit title"),
        ("Wheel", "Move selection / switch lists"),
    ]),
];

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

pub fn help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let mut lines = Vec::new();
    for (group, keys) in HELP {
        if !lines.is_empty() {
            lines.push(Line::raw(""));
        }
        lines.push(Line::styled(*group, Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
        for (key, what) in keys.iter() {
            lines.push(Line::from(vec![
                Span::styled(format!("  {key:<12}"), Style::new().fg(theme.bright)),
                Span::styled(*what, Style::new().fg(theme.fg)),
            ]));
        }
    }
    let height = lines.len() as u16 + 2;
    let rect = centered(area, 64, height);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, " Keys ".to_string()).title_bottom(Span::styled(" any key closes ", Style::new().fg(theme.dim)));
    frame.render_widget(Paragraph::new(lines).block(block), rect);
}

pub fn notes(frame: &mut Frame, area: Rect, theme: &Theme, task_title: &str, editor: &TextArea) {
    let rect = centered(area, (area.width * 7 / 10).max(30), (area.height * 6 / 10).max(8));
    frame.render_widget(Clear, rect);
    let title = format!(" Notes · {} ", text::fit(task_title, (rect.width as usize).saturating_sub(12)));
    let block = frame_block(theme, title).title_bottom(Span::styled(" Ctrl-S save · Esc cancel ", Style::new().fg(theme.dim)));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let (row, col) = editor.cursor_row_col();
    let scroll = row.saturating_sub(inner.height as usize - 1);
    let lines: Vec<Line> = editor
        .text()
        .split('\n')
        .skip(scroll)
        .take(inner.height as usize)
        .map(|l| Line::styled(l.to_string(), Style::new().fg(theme.fg)))
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);

    let current = editor.text().split('\n').nth(row).unwrap_or("");
    let before: String = current.graphemes(true).take(col).collect();
    let x = inner.x + (text::width(&before) as u16).min(inner.width - 1);
    frame.set_cursor_position((x, inner.y + (row - scroll) as u16));
}
