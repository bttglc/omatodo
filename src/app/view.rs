//! The rows of the list pane for the current list, filter and day.

use chrono::FixedOffset;

use crate::domain::rules::{list_tasks, Ctx};
use crate::domain::sections::{logbook_sections, today_sections, upcoming_sections, Section, SectionKey};
use crate::domain::task::{ListId, Task};
use crate::domain::world::World;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Header(String, SectionKey),
    Task(Task, SectionKey),
    Empty(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    pub rows: Vec<Row>,
    /// Indices into `rows` the cursor may rest on: tasks, plus Upcoming day headers.
    pub selectable: Vec<usize>,
}

impl View {
    pub fn build(list: ListId, world: &World, ctx: &Ctx, offset: FixedOffset, filter: &str) -> View {
        let members: Vec<Task> = list_tasks(world, list, ctx).into_iter().filter(|t| matches(t, filter)).collect();
        let sections = match list {
            ListId::Today => today_sections(members, ctx),
            ListId::Upcoming => upcoming_sections(members, ctx.today),
            ListId::Logbook => logbook_sections(members, ctx.today, offset),
            _ => vec![Section::plain("", members)],
        };

        let mut rows = Vec::new();
        for section in sections {
            if !section.title.is_empty() {
                rows.push(Row::Header(section.title, section.key.clone()));
            }
            rows.extend(section.tasks.into_iter().map(|t| Row::Task(t, section.key.clone())));
        }
        if !rows.iter().any(|r| matches!(r, Row::Task(..) | Row::Header(_, SectionKey::Day(_)))) {
            let message = if filter.is_empty() { empty_message(list) } else { "No matches" };
            rows.push(Row::Empty(message.to_string()));
        }
        let selectable = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, Row::Task(..) | Row::Header(_, SectionKey::Day(_))))
            .map(|(i, _)| i)
            .collect();
        View { rows, selectable }
    }
}

fn matches(task: &Task, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    let needle = filter.to_lowercase();
    task.title.to_lowercase().contains(&needle) || task.notes.to_lowercase().contains(&needle)
}

fn empty_message(list: ListId) -> &'static str {
    match list {
        ListId::Inbox => "Inbox is empty",
        ListId::Today => "Nothing planned for today",
        ListId::Upcoming => "Nothing scheduled",
        ListId::Anytime => "Nothing to do anytime",
        ListId::Someday => "No someday ideas",
        ListId::Logbook => "Nothing logged yet",
        ListId::Trash => "Trash is empty",
    }
}
