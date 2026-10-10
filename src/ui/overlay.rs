//! Centered pop-ups: the key reference and the notes editor.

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

const HELP: &[(&str, &[(&str, &str)])] = &[
    ("Move", &[
        ("j k  ↓ ↑", "Next / previous"),
        ("g G", "Top / bottom"),
        ("h l  Tab", "Sidebar / list"),
        ("1 … 7", "Inbox … Trash"),
        ("/  Esc", "Filter / clear filter"),
        ("#", "Filter by tag"),
        ("F", "Search everything"),
    ]),
    ("When", &[
        ("t", "Today"),
        ("e", "This Evening"),
        ("w", "Pick a date (tomorrow, fri 9am, +3d, oct 20…)"),
        ("R", "Repeat (daily, every mon,thu, after 3 days)"),
        ("a", "Anytime"),
        ("s", "Someday"),
        ("I", "Back to Inbox"),
    ]),
    ("Edit", &[
        ("n o Space", "New to-do below"),
        ("O", "New to-do above"),
        ("i", "Edit title"),
        ("Enter", "Open project/area · edit to-do"),
        ("N", "Edit notes"),
        ("x", "Complete / reopen"),
        ("X", "Cancel / reopen"),
        ("J K", "Move down / up"),
        ("d  Del", "Move to Trash"),
        ("r", "Restore from Trash"),
        ("m", "Move to area/project/heading"),
        ("T", "Tags"),
        ("c", "Checklist"),
        ("!", "Deadline"),
    ]),
    ("Projects", &[
        ("P", "New project"),
        ("A", "New area"),
        ("H", "New heading (in a project)"),
        ("Backspace", "Back"),
    ]),
    ("Lists", &[
        ("u  Ctrl-r", "Undo / redo"),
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

fn help_lines(theme: &Theme, groups: &[(&str, &[(&str, &str)])]) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (group, keys) in groups {
        if !lines.is_empty() {
            lines.push(Line::raw(""));
        }
        lines.push(Line::styled(group.to_string(), Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)));
        for (key, what) in keys.iter() {
            lines.push(Line::from(vec![
                Span::styled(format!("  {key:<12}"), Style::new().fg(theme.bright)),
                Span::styled(what.to_string(), Style::new().fg(theme.fg)),
            ]));
        }
    }
    lines
}

/// Key reference in two columns (one when the terminal is narrow).
pub fn help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let split = 3;
    let (left, right) = HELP.split_at(split);
    let two_columns = area.width >= 100;
    let (left_lines, right_lines) = if two_columns {
        (help_lines(theme, left), help_lines(theme, right))
    } else {
        (help_lines(theme, HELP), Vec::new())
    };
    let height = left_lines.len().max(right_lines.len()) as u16 + 2;
    let rect = centered(area, if two_columns { 100 } else { 64 }, height);
    frame.render_widget(Clear, rect);
    let block = frame_block(theme, " Keys ".to_string()).title_bottom(Span::styled(" any key closes ", Style::new().fg(theme.dim)));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if two_columns {
        let half = inner.width / 2;
        frame.render_widget(Paragraph::new(left_lines), Rect::new(inner.x + 1, inner.y, half - 1, inner.height));
        frame.render_widget(Paragraph::new(right_lines), Rect::new(inner.x + half, inner.y, inner.width - half, inner.height));
    } else {
        frame.render_widget(Paragraph::new(left_lines), Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(1), inner.height));
    }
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

pub fn picker(frame: &mut Frame, area: Rect, theme: &Theme, picker: &Picker) {
    let matches = picker.matches();
    let rect = centered(area, 56.min(area.width), (matches.len() as u16 + 4).clamp(6, 20));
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
    for (row, (i, item)) in matches.iter().enumerate().skip(first).take(visible).enumerate() {
        let hint = if item.hint.is_empty() { String::new() } else { format!("  {}", item.hint) };
        let label = text::fit(&item.label, (inner.width as usize).saturating_sub(text::width(&hint) + 2));
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled(label, Style::new().fg(theme.fg)),
            Span::styled(hint, Style::new().fg(theme.dim)),
        ]);
        let style = if i == picker.selected { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(style), Rect::new(inner.x, inner.y + 1 + row as u16, inner.width, 1));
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
        .title_bottom(Span::styled(" n add · x check · i edit · d delete · Esc close ", Style::new().fg(theme.dim)));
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
    let mut y = inner.y;
    let editing = state.edit.as_ref();
    for (i, item) in items.iter().enumerate() {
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
            Span::styled(text::fit(&body, inner.width as usize - prefix), style),
        ]);
        let row_style = if i == state.cursor && editing.is_none() { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(row_style), Rect::new(inner.x, y, inner.width, 1));
        if let Some(col) = cursor {
            frame.set_cursor_position((inner.x + (col as u16).min(inner.width - 1), y));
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
        frame.set_cursor_position((inner.x + ((prefix + text::width(editor.before_cursor())) as u16).min(inner.width - 1), y));
    }
}
