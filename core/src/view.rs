//! The rows of the list pane for the current place, filter and day.

use chrono::FixedOffset;

pub use crate::details::{appointment_time, details, relative_day, shows_notes, today_star, Detail, DetailKind};

use anyhow::Result;

use crate::domain::rules::{bucket, is_live, list_tasks, log_cutoff, parent_active, upcoming_day, Bucket, Ctx, LogbookMode};
use crate::store::{OrderField, Store};
use crate::domain::sections::{
    area_sections, grouped_sections, logbook_sections, project_sections, upcoming_sections, Section,
    SectionKey,
};
use crate::domain::day::Day;
use crate::domain::sidebar::Place;
use crate::domain::task::{Kind, ListId, Task};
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

/// What shares a manual order with `like` in `place`, in display order (the day in Upcoming; the
/// same kind and container in Anytime and Someday; the heading in a project).
pub fn order_group(world: &World, ctx: &Ctx, place: Place, like: &Task) -> Vec<i64> {
    let same_container = |t: &Task| t.project == like.project && t.area == like.area;
    match place {
        Place::List(list) => list_tasks(world, list, ctx)
            .into_iter()
            .filter(|t| match list {
                ListId::Upcoming => upcoming_day(t) == upcoming_day(like),
                ListId::Anytime | ListId::Someday => t.kind == like.kind && same_container(t),
                _ => true,
            })
            .map(|t| t.id)
            .collect(),
        Place::Project(project) => {
            world.children_iter(project).filter(|t| is_live(t, ctx) && t.heading == like.heading).map(|t| t.id).collect()
        }
        Place::Area(area) => {
            let mut members: Vec<&Task> =
                world.tasks.iter().filter(|t| t.kind == like.kind && !t.is_template() && t.area == Some(area) && is_live(t, ctx)).collect();
            if like.kind == Kind::Project {
                members.sort_by(|a, b| {
                    (bucket(a, ctx) == Bucket::Someday, a.index, a.created, a.uid.as_str()).cmp(&(
                        bucket(b, ctx) == Bucket::Someday,
                        b.index,
                        b.created,
                        b.uid.as_str(),
                    ))
                });
            } else {
                members.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));
            }
            members.into_iter().map(|t| t.id).collect()
        }
    }
}

/// Today keeps its own order; every other list orders by the to-do's position.
pub fn order_field(place: Place) -> OrderField {
    if place == Place::List(ListId::Today) { OrderField::TodayIndex } else { OrderField::Index }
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
        let needle = filter.to_lowercase();
        let matches_filters = |t: &Task| matches_lower(t, &needle) && tag.is_none_or(|tag| world.has_tag(t, tag));
        let keep = |tasks: Vec<Task>| -> Vec<Task> {
            if needle.is_empty() && tag.is_none() {
                tasks
            } else {
                tasks.into_iter().filter(&matches_filters).collect()
            }
        };
        let filtered = |sections: Vec<Section>| -> Vec<Section> {
            if needle.is_empty() && tag.is_none() {
                sections
            } else {
                sections.into_iter().map(|s| Section { tasks: keep(s.tasks), ..s }).collect()
            }
        };
        let sections = match place {
            Place::List(list) => {
                let members = keep(list_tasks(world, list, ctx));
                match list {
                    ListId::Today => vec![Section::plain("", members)],
                    ListId::Upcoming => {
                        let mut sections = upcoming_sections(members, ctx.today, holidays);
                        let mut templates: Vec<Task> = world
                            .tasks
                            .iter()
                            .filter(|t| t.is_template() && !t.trashed && parent_active(t, world, ctx) && matches_filters(t))
                            .cloned()
                            .collect();
                        templates.sort_by(|a, b| {
                            (a.start_date.is_none(), a.start_date, a.created, a.uid.as_str()).cmp(&(
                                b.start_date.is_none(),
                                b.start_date,
                                b.created,
                                b.uid.as_str(),
                            ))
                        });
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

fn matches_lower(task: &Task, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    contains_lower(&task.title, needle) || contains_lower(&task.notes, needle)
}

fn contains_lower(haystack: &str, needle: &str) -> bool {
    if haystack.is_ascii() && needle.is_ascii() {
        let nb = needle.as_bytes();
        let hb = haystack.as_bytes();
        return nb.len() <= hb.len() && hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb));
    }
    haystack.to_lowercase().contains(needle)
}

/// What an empty list says: the situation only. How to fill it is each app's to say (a key on the
/// terminal, a tap on the phone).
pub fn empty_message(place: Place) -> &'static str {
    match place {
        Place::List(ListId::Inbox) => "Inbox is empty",
        Place::List(ListId::Today) => "Nothing planned for today",
        Place::List(ListId::Upcoming) => "Nothing scheduled",
        Place::List(ListId::Anytime) => "Nothing to do anytime",
        Place::List(ListId::Someday) => "No someday ideas",
        Place::List(ListId::Logbook) => "Nothing logged yet",
        Place::List(ListId::Trash) => "Trash is empty",
        Place::Project(_) => "No to-dos yet",
        Place::Area(_) => "Nothing in this area yet",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::task::Start;
    use crate::store::NewTask;

    #[test]
    fn empty_messages_name_no_keys() {
        // The terminal and the phone each add how to fill a list: a key there, a tap here.
        let places = [Place::Project(1), Place::Area(1)].into_iter().chain(ListId::ALL.iter().map(|l| Place::List(*l)));
        for place in places {
            let said = empty_message(place);
            assert!(!said.contains("press") && !said.contains(" n ") && !said.contains(" P "), "{place:?}: {said}");
        }
    }

    #[test]
    fn order_group_in_upcoming_is_the_day() {
        let store = Store::in_memory().unwrap();
        let today = crate::domain::day::from_text("2026-10-12").unwrap();
        let tomorrow = crate::domain::day::from_text("2026-10-13").unwrap();
        let later = crate::domain::day::from_text("2026-10-15").unwrap();
        let mut ids = Vec::new();
        for (title, day) in [("A", tomorrow), ("B", tomorrow), ("C", later)] {
            ids.push(store.insert(NewTask { title: title.into(), start: Start::Later, start_date: Some(day), now: 1, ..NewTask::default() }).unwrap());
        }
        let world = load_world(&store).unwrap();
        let ctx = Ctx { today, now: 10, log_cutoff: i64::MIN };
        let like = world.task(ids[0]).unwrap().clone();
        let mut group = order_group(&world, &ctx, Place::List(ListId::Upcoming), &like);
        group.sort();
        assert_eq!(group, ids[..2].to_vec(), "the same day, not the later one");
        assert_eq!(order_field(Place::List(ListId::Today)), OrderField::TodayIndex);
    }
}
