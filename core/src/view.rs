//! The rows of the list pane for the current place, filter and day.

use chrono::FixedOffset;

use anyhow::Result;

use crate::domain::rules::{list_tasks, log_cutoff, parent_active, Ctx, LogbookMode};
use crate::store::Store;
use crate::domain::sections::{
    area_sections, grouped_sections, logbook_sections, project_sections, upcoming_sections, Section,
    SectionKey,
};
use crate::domain::day::Day;
use crate::domain::sidebar::Place;
use crate::domain::task::{ListId, Task};
use crate::domain::world::World;

// Rows are rebuilt per screen and number in the hundreds at most; boxing the task would only add
// indirection.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Header(String, SectionKey),
    Task(Task, SectionKey),
    Empty(String),
    /// A dim line that is not a to-do, such as a holiday in a month section.
    Info(String),
}

/// Where "log completed now" is remembered (the Logbook's cutoff when it is set by hand).
pub const MANUAL_LOG_KEY: &str = "manual_log_time";

/// Everything in the database, as the lists are computed from it.
pub fn load_world(store: &Store) -> Result<World> {
    Ok(World::new(store.all_tasks()?, store.all_areas()?)
        .with_tags(store.all_tags()?, store.task_tag_links()?)
        .with_checklists(store.all_checklist_items()?))
}

/// The moment the lists are computed for: `midnight` is today's start in local time, which decides
/// what the Logbook already holds (by the person's `logbook` setting, or by hand).
pub fn ctx_at(store: &Store, today: Day, now: i64, midnight: i64, logbook: LogbookMode) -> Result<Ctx> {
    let manual: Option<i64> = store.get_setting(MANUAL_LOG_KEY)?.and_then(|v| v.parse().ok());
    let cutoff = log_cutoff(logbook, now, midnight, manual).max(manual.unwrap_or(i64::MIN));
    Ok(Ctx { today, now, log_cutoff: cutoff })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    pub rows: Vec<Row>,
    /// Indices into `rows` the cursor may rest on: tasks, plus headers that stand for something
    /// (an Upcoming day, a project, an area, a heading).
    pub selectable: Vec<usize>,
}

fn selectable_header(key: &SectionKey) -> bool {
    matches!(key, SectionKey::Day(_) | SectionKey::Project(_) | SectionKey::Area(_) | SectionKey::Heading(_))
}

impl View {
    pub fn build(
        place: Place,
        world: &World,
        ctx: &Ctx,
        offset: FixedOffset,
        filter: &str,
        tag: Option<i64>,
        holidays: &[(Day, String)],
    ) -> View {
        let keep = |tasks: Vec<Task>| -> Vec<Task> {
            tasks
                .into_iter()
                .filter(|t| matches(t, filter) && tag.is_none_or(|tag| world.has_tag(t, tag)))
                .collect()
        };
        let filtered = |sections: Vec<Section>| -> Vec<Section> {
            sections.into_iter().map(|s| Section { tasks: keep(s.tasks), ..s }).collect()
        };
        let sections = match place {
            Place::List(list) => {
                let members = keep(list_tasks(world, list, ctx));
                match list {
                    ListId::Today => vec![Section::plain("", members)],
                    ListId::Upcoming => {
                        let mut sections = upcoming_sections(members, ctx.today, holidays);
                        let mut templates: Vec<Task> = keep(
                            world
                                .tasks
                                .iter()
                                .filter(|t| t.is_template() && !t.trashed && parent_active(t, world, ctx))
                                .cloned()
                                .collect(),
                        );
                        templates.sort_by_key(|t| (t.start_date.is_none(), t.start_date, t.created, t.uid.clone()));
                        if !templates.is_empty() {
                            sections.push(Section {
                                title: "Repeating".to_string(),
                                key: SectionKey::Repeating,
                                tasks: templates,
                            });
                        }
                        if !filter.is_empty() || tag.is_some() {
                            // The empty week is a calendar; while searching it is just noise.
                            sections.retain(|s| !s.tasks.is_empty());
                        }
                        sections
                    }
                    ListId::Logbook => logbook_sections(members, ctx.today, offset),
                    ListId::Anytime | ListId::Someday => grouped_sections(world, list, members, ctx),
                    ListId::Inbox | ListId::Trash => vec![Section::plain("", members)],
                }
            }
            Place::Project(id) => filtered(project_sections(world, id, ctx)),
            Place::Area(id) => filtered(area_sections(world, id, ctx)),
        };

        let mut rows = Vec::new();
        for section in sections {
            if !section.title.is_empty() {
                rows.push(Row::Header(section.title, section.key.clone()));
            }
            if let SectionKey::Range(start, end) = section.key {
                rows.extend(
                    holidays
                        .iter()
                        .filter(|(d, _)| start <= *d && *d <= end)
                        .map(|(d, name)| Row::Info(format!("{} {name}", d.format("%b %-d")))),
                );
            }
            rows.extend(section.tasks.into_iter().map(|t| Row::Task(t, section.key.clone())));
        }
        let is_selectable = |r: &Row| match r {
            Row::Task(..) => true,
            Row::Header(_, key) => selectable_header(key),
            Row::Empty(_) | Row::Info(_) => false,
        };
        if !rows.iter().any(is_selectable) {
            let message = if filter.is_empty() && tag.is_none() { empty_message(place) } else { "No matches" };
            rows.push(Row::Empty(message.to_string()));
        }
        let selectable = rows.iter().enumerate().filter(|(_, r)| is_selectable(r)).map(|(i, _)| i).collect();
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

fn empty_message(place: Place) -> &'static str {
    match place {
        Place::List(ListId::Inbox) => "Inbox is empty",
        Place::List(ListId::Today) => "Nothing planned for today",
        Place::List(ListId::Upcoming) => "Nothing scheduled",
        Place::List(ListId::Anytime) => "Nothing to do anytime",
        Place::List(ListId::Someday) => "No someday ideas",
        Place::List(ListId::Logbook) => "Nothing logged yet",
        Place::List(ListId::Trash) => "Trash is empty",
        Place::Project(_) => "No to-dos yet — press n to add one",
        Place::Area(_) => "Nothing in this area yet — n adds a to-do, P a project",
    }
}
