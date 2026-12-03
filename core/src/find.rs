//! Going somewhere: everything Find offers (lists, to-dos, projects, areas, tags), where each to-do
//! lives, and where a to-do or project can be moved. The terminal's pickers and the phone's search
//! and Move use these, so both offer the same things the same way.

use crate::capture::describe;
use crate::domain::rules::{in_list, is_live, Ctx};
use crate::domain::sidebar::{place_title, Place};
use crate::domain::task::{Kind, ListId, Start, Status, Task};
use crate::domain::title::Schedule;
use crate::domain::when::When;
use crate::domain::world::World;
use crate::store::Destination;

/// What choosing a Find result does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Open a place, with this to-do selected there.
    Place(Place, Option<i64>),
    /// Show what has this tag.
    Tag(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindItem {
    pub label: String,
    /// Where it lives and when ("Kitchen · Tomorrow"), or its kind ("Area", "Tag").
    pub hint: String,
    /// More text that matches without being shown (a to-do's notes).
    pub search: String,
    pub target: Target,
}

/// Where a to-do lives: its project, its area, or the first list that shows it (logged to-dos
/// live in the Logbook; a project is its own place).
pub fn home_of(world: &World, ctx: &Ctx, task: &Task) -> Place {
    if task.kind == Kind::Project {
        return Place::Project(task.id);
    }
    if in_list(task, ListId::Logbook, world, ctx) {
        return Place::List(ListId::Logbook);
    }
    if let Some(project) = world.project_of(task)
        && is_live(project, ctx)
    {
        return Place::Project(project.id);
    }
    if let Some(area) = task.area
        && world.area(area).is_some()
    {
        return Place::Area(area);
    }
    [ListId::Today, ListId::Inbox, ListId::Upcoming, ListId::Anytime, ListId::Someday]
        .into_iter()
        .find(|l| in_list(task, *l, world, ctx))
        .map_or(Place::List(ListId::Anytime), Place::List)
}

/// When a to-do is, said as everywhere ("Tomorrow at 09:00 · due Friday"); none when it is
/// simply in Today and shown there.
pub fn when_words(task: &Task, home: Place, today: crate::domain::day::Day) -> Option<String> {
    let in_today = home == Place::List(ListId::Today);
    let when = task.start_date.and_then(|day| match (day <= today && task.start == Start::Anytime, in_today) {
        (true, true) => None,
        (true, false) => Some(When::Today),
        (false, _) => Some(When::Date(day)),
    });
    let schedule = Schedule { when, time: when.and(task.reminder), deadline: task.deadline, repeat: None };
    let words = describe(&schedule, today);
    (!words.is_empty()).then_some(words)
}

/// Everything you can go to: the lists, then to-dos and projects (open first, most recently
/// touched first), then areas and tags.
pub fn items(world: &World, ctx: &Ctx) -> Vec<FindItem> {
    let mut items: Vec<FindItem> = ListId::ALL
        .iter()
        .map(|&list| FindItem {
            label: place_title(world, Place::List(list)),
            hint: "List".to_string(),
            search: String::new(),
            target: Target::Place(Place::List(list), None),
        })
        .collect();
    let mut tasks: Vec<&Task> = world
        .tasks
        .iter()
        .filter(|t| t.kind != Kind::Heading && !t.is_template() && !t.trashed && world.project_of(t).is_none_or(|p| !p.trashed))
        .collect();
    tasks.sort_by_key(|t| (t.status != Status::Open, std::cmp::Reverse(t.modified), t.id));
    for task in tasks {
        let home = home_of(world, ctx, task);
        let mut hint = if task.kind == Kind::Project {
            match world.area_of(task) {
                Some(area) => format!("Project · {}", area.title),
                None => "Project".to_string(),
            }
        } else {
            let mut parts = vec![place_title(world, home)];
            parts.extend(when_words(task, home, ctx.today));
            parts.join(" · ")
        };
        if task.status != Status::Open {
            hint.push_str(" · done");
        }
        let select = (task.kind != Kind::Project).then_some(task.id);
        items.push(FindItem { label: task.title.clone(), hint, search: task.notes.clone(), target: Target::Place(home, select) });
    }
    items.extend(world.areas.iter().map(|a| FindItem {
        label: a.title.clone(),
        hint: "Area".to_string(),
        search: String::new(),
        target: Target::Place(Place::Area(a.id), None),
    }));
    items.extend(world.tags.iter().map(|t| FindItem {
        label: format!("#{}", t.title),
        hint: "Tag".to_string(),
        search: String::new(),
        target: Target::Tag(t.id),
    }));
    items
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveTarget {
    pub label: String,
    /// "Area", "Project", "Heading" (empty for the Inbox and "No area").
    pub hint: String,
    pub destination: Destination,
}

/// Where a to-do (or, with `project` set, a project) can be moved: the Inbox, areas, live projects
/// and their headings — a project only between areas.
pub fn move_targets(world: &World, ctx: &Ctx, project: bool) -> Vec<MoveTarget> {
    let item = |label: String, hint: &str, destination: Destination| MoveTarget { label, hint: hint.to_string(), destination };
    let mut areas: Vec<_> = world.areas.iter().collect();
    areas.sort_by(|a, b| (a.index, a.uid.as_str()).cmp(&(b.index, b.uid.as_str())));
    let mut items = Vec::new();
    if project {
        items.push(item("No area".to_string(), "", Destination::NoArea));
        items.extend(areas.iter().map(|a| item(a.title.clone(), "Area", Destination::Area(a.id))));
        return items;
    }
    items.push(item("Inbox".to_string(), "", Destination::Inbox));
    items.extend(areas.iter().map(|a| item(a.title.clone(), "Area", Destination::Area(a.id))));
    let mut projects: Vec<&Task> = world.tasks.iter().filter(|t| t.kind == Kind::Project && is_live(t, ctx)).collect();
    projects.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));
    for project in projects {
        let label = match world.area_of(project) {
            Some(area) => format!("{} › {}", area.title, project.title),
            None => project.title.clone(),
        };
        items.push(item(label, "Project", Destination::Project(project.id)));
        for heading in world.headings_iter(project.id).filter(|h| is_live(h, ctx)) {
            items.push(item(format!("{} › {}", project.title, heading.title), "Heading", Destination::Heading(heading.id)));
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{NewTask, Store};
    use crate::view::load_world;

    fn today() -> crate::domain::day::Day {
        crate::domain::day::from_text("2026-10-12").unwrap()
    }

    #[test]
    fn find_items_cover_every_kind() {
        let store = Store::in_memory().unwrap();
        let area = store.insert_area("Home").unwrap();
        store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, area: Some(area), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let id = store.insert(NewTask { title: "Call mom".into(), now: 2, ..NewTask::default() }).unwrap();
        store.set_task_tags(id, &["calls".to_string()]).unwrap();
        let world = load_world(&store).unwrap();
        let ctx = Ctx { today: today(), now: 10, log_cutoff: i64::MIN };
        let found: Vec<(String, String)> = items(&world, &ctx).into_iter().map(|i| (i.label, i.hint)).collect();
        for wanted in [("Today", "List"), ("Kitchen", "Project · Home"), ("Call mom", "Inbox"), ("Home", "Area"), ("#calls", "Tag")] {
            assert!(found.contains(&(wanted.0.to_string(), wanted.1.to_string())), "{wanted:?} in {found:?}");
        }
    }

    #[test]
    fn move_targets_offer_projects_and_headings() {
        let store = Store::in_memory().unwrap();
        let project = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        store.insert(NewTask { title: "Buy".into(), kind: Kind::Heading, project: Some(project), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let world = load_world(&store).unwrap();
        let ctx = Ctx { today: today(), now: 10, log_cutoff: i64::MIN };
        let labels: Vec<String> = move_targets(&world, &ctx, false).into_iter().map(|t| t.label).collect();
        assert_eq!(labels, ["Inbox", "Kitchen", "Kitchen › Buy"]);
        assert_eq!(move_targets(&world, &ctx, true).into_iter().map(|t| t.label).collect::<Vec<_>>(), ["No area"]);
    }
}
