//! The list switcher: Inbox, then Today…Someday, then Logbook and Trash.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use super::{icons, selection_style, text};
use crate::app::{App, Focus};
use crate::domain::task::ListId;
use crate::theme::list_color;

/// Sidebar rows; `None` is a spacer between groups.
const LAYOUT: [Option<ListId>; 9] = [
    Some(ListId::Inbox),
    None,
    Some(ListId::Today),
    Some(ListId::Upcoming),
    Some(ListId::Anytime),
    Some(ListId::Someday),
    None,
    Some(ListId::Logbook),
    Some(ListId::Trash),
];

/// Lists that show an open-items badge.
fn shows_count(list: ListId) -> bool {
    matches!(list, ListId::Inbox | ListId::Today | ListId::Anytime | ListId::Someday)
}

/// Draws the sidebar and records the screen row of each list in `rows` (for mouse clicks).
pub fn draw(frame: &mut Frame, area: Rect, app: &App, rows: &mut Vec<(u16, ListId)>) {
    let theme = app.theme();
    let block = Block::new().borders(Borders::RIGHT).border_style(Style::new().fg(theme.muted));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 4 {
        return;
    }
    let counts = app.counts();
    let icon_set = app.config().icons;

    for (i, slot) in LAYOUT.iter().enumerate() {
        let y = inner.y + 1 + i as u16;
        if y >= inner.bottom() {
            break;
        }
        let Some(list) = *slot else { continue };
        rows.push((y, list));
        let selected = list == app.list();
        let count = counts.iter().find(|(l, _)| *l == list).map_or(0, |(_, n)| *n);
        let badge = if shows_count(list) && count > 0 { count.to_string() } else { String::new() };

        let marker = if selected && app.focus() == Focus::List { "▌" } else { " " };
        let icon = icons::list(icon_set, list);
        let title_style = if selected {
            Style::new().fg(theme.bright).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme.fg)
        };
        let used = text::width(marker) + 1 + text::width(icon) + 2 + text::width(list.title());
        let gap = (inner.width as usize).saturating_sub(used + text::width(&badge) + 1);
        let line = Line::from(vec![
            Span::styled(marker, Style::new().fg(theme.accent)),
            Span::raw(" "),
            Span::styled(icon, Style::new().fg(list_color(theme, list))),
            Span::raw("  "),
            Span::styled(list.title(), title_style),
            Span::raw(" ".repeat(gap)),
            Span::styled(badge, Style::new().fg(theme.dim)),
        ]);
        let row_style = if selected && app.focus() == Focus::Sidebar { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(row_style), Rect::new(inner.x, y, inner.width, 1));
    }
}
