//! The place switcher: lists, then projects without an area, then areas with their projects.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use super::list::place_icon;
use super::{selection_style, text};
use crate::app::{App, Focus};
use crate::domain::sidebar::{Place, SidebarEntry};
use crate::domain::task::ListId;

/// Lists that show an open-items badge.
fn shows_count(list: ListId) -> bool {
    matches!(list, ListId::Inbox | ListId::Today | ListId::Anytime | ListId::Someday)
}

/// Draws the sidebar, scrolled so the current place is visible; records each place's screen row
/// in `rows` (for mouse clicks).
pub fn draw(frame: &mut Frame, area: Rect, app: &App, offset: &mut usize, rows: &mut Vec<(u16, Place)>) {
    let theme = app.theme();
    let block = Block::new().borders(Borders::RIGHT).border_style(Style::new().fg(theme.muted));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 4 || inner.height < 2 {
        return;
    }
    let entries = app.sidebar();
    let height = (inner.height - 1) as usize;
    if let Some(current) = entries.iter().position(|e| *e == SidebarEntry::Place(app.place(), depth_of(entries, app.place()))) {
        if current < *offset {
            *offset = current;
        } else if current >= *offset + height {
            *offset = current + 1 - height;
        }
    }
    *offset = (*offset).min(entries.len().saturating_sub(height));
    let counts = app.counts();

    for (i, entry) in entries.iter().enumerate().skip(*offset).take(height) {
        let y = inner.y + 1 + (i - *offset) as u16;
        let SidebarEntry::Place(place, depth) = *entry else { continue };
        rows.push((y, place));
        let selected = place == app.place();
        let badge = match place {
            Place::List(list) if shows_count(list) => {
                let n = counts.iter().find(|(l, _)| *l == list).map_or(0, |(_, n)| *n);
                if n > 0 { n.to_string() } else { String::new() }
            }
            _ => String::new(),
        };
        let marker = if selected && app.focus() == Focus::List { "▌" } else { " " };
        let (icon, color) = place_icon(app, place);
        let indent = " ".repeat(1 + 2 * depth as usize);
        let title_style = match (selected, place) {
            (true, _) => Style::new().fg(theme.bright).add_modifier(Modifier::BOLD),
            (false, Place::Area(_)) => Style::new().fg(theme.fg).add_modifier(Modifier::BOLD),
            _ => Style::new().fg(theme.fg),
        };
        let used = text::width(marker) + indent.len() + text::width(icon) + 2;
        let room = (inner.width as usize).saturating_sub(used + text::width(&badge) + 1);
        let title = text::fit(&app.place_title(place), room);
        let gap = room.saturating_sub(text::width(&title));
        let line = Line::from(vec![
            Span::styled(marker, Style::new().fg(theme.accent)),
            Span::raw(indent),
            Span::styled(icon, Style::new().fg(color)),
            Span::raw("  "),
            Span::styled(title, title_style),
            Span::raw(" ".repeat(gap)),
            Span::styled(badge, Style::new().fg(theme.dim)),
        ]);
        let row_style = if selected && app.focus() == Focus::Sidebar { selection_style(theme) } else { Style::new() };
        frame.render_widget(Paragraph::new(line).style(row_style), Rect::new(inner.x, y, inner.width, 1));
    }
}

fn depth_of(entries: &[SidebarEntry], place: Place) -> u8 {
    entries
        .iter()
        .find_map(|e| match e {
            SidebarEntry::Place(p, d) if *p == place => Some(*d),
            _ => None,
        })
        .unwrap_or(0)
}
