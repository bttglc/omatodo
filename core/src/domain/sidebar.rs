//! Where the user can be (a list, a project, an area) and what the sidebar shows.

use std::collections::HashMap;

use super::rules::{bucket, is_live, Bucket, Ctx};
use super::task::{Kind, ListId, Task};
use super::world::World;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    List(ListId),
    Project(i64),
    Area(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarEntry {
    /// A place and its indentation depth (projects under an area are 1).
    Place(Place, u8),
    Spacer,
}

/// Projects shown in the sidebar: live and not parked in Someday.
pub fn sidebar_projects<'a>(world: &'a World, ctx: &Ctx, area: Option<i64>) -> Vec<&'a Task> {
    let mut projects: Vec<&Task> = world
        .tasks
        .iter()
        .filter(|t| t.kind == Kind::Project && t.area == area && is_live(t, ctx) && bucket(t, ctx) != Bucket::Someday)
        .collect();
    projects.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));
    projects
}

/// A place's name: the list's, the project's or the area's.
pub fn place_title(world: &World, place: Place) -> String {
    match place {
        Place::List(list) => list.title().to_string(),
        Place::Project(id) => world.task(id).map_or_else(String::new, |t| t.title.clone()),
        Place::Area(id) => world.area(id).map_or_else(String::new, |a| a.title.clone()),
    }
}

pub fn sidebar_entries(world: &World, ctx: &Ctx) -> Vec<SidebarEntry> {
    use SidebarEntry::{Place as P, Spacer};
    let list = |l| P(Place::List(l), 0);
    let mut entries = vec![
        list(ListId::Inbox),
        Spacer,
        list(ListId::Today),
        list(ListId::Upcoming),
        list(ListId::Anytime),
        list(ListId::Someday),
        Spacer,
        list(ListId::Logbook),
        list(ListId::Trash),
    ];
    let mut by_area: HashMap<Option<i64>, Vec<&Task>> = HashMap::new();
    for t in &world.tasks {
        if t.kind == Kind::Project && is_live(t, ctx) && bucket(t, ctx) != Bucket::Someday {
            by_area.entry(t.area).or_default().push(t);
        }
    }
    for list in by_area.values_mut() {
        list.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));
    }
    if let Some(loose) = by_area.remove(&None) {
        entries.push(Spacer);
        entries.extend(loose.into_iter().map(|p| P(Place::Project(p.id), 0)));
    }
    let mut areas: Vec<_> = world.areas.iter().collect();
    areas.sort_by(|a, b| (a.index, a.uid.as_str()).cmp(&(b.index, b.uid.as_str())));
    for area in areas {
        entries.push(Spacer);
        entries.push(P(Place::Area(area.id), 0));
        if let Some(projects) = by_area.remove(&Some(area.id)) {
            entries.extend(projects.into_iter().map(|p| P(Place::Project(p.id), 1)));
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::area::Area;
    use crate::domain::day::from_text;
    use crate::domain::rules::Ctx;
    use crate::domain::task::{Kind, ListId, Start, Task};
    use crate::domain::world::World;

    fn ctx() -> Ctx {
        Ctx { today: from_text("2026-10-10").unwrap(), now: 0, log_cutoff: i64::MIN }
    }

    fn project(id: i64, start: Start, area: Option<i64>, index: i64) -> Task {
        let mut p = Task::new_open(id, &format!("P{id}"));
        p.kind = Kind::Project;
        p.start = start;
        p.area = area;
        p.index = index;
        p
    }

    #[test]
    fn sidebar_lists_active_projects_under_areas() {
        let areas = vec![Area { id: 1, title: "Home".into(), index: 0, uid: "1".into() }, Area { id: 2, title: "Work".into(), index: 10, uid: "2".into() }];
        let mut trashed = project(13, Start::Anytime, None, 3);
        trashed.trashed = true;
        let world = World::new(
            vec![
                project(10, Start::Anytime, None, 1),
                project(11, Start::Later, None, 2), // Someday: not in the sidebar
                trashed,
                project(20, Start::Anytime, Some(2), 1),
                project(21, Start::Anytime, Some(2), 0),
            ],
            areas,
        );
        let places: Vec<(Place, u8)> = sidebar_entries(&world, &ctx())
            .into_iter()
            .filter_map(|e| match e {
                SidebarEntry::Place(p, depth) => Some((p, depth)),
                SidebarEntry::Spacer => None,
            })
            .collect();
        let expected: Vec<(Place, u8)> = ListId::ALL
            .iter()
            .map(|l| (Place::List(*l), 0))
            .chain([
                (Place::Project(10), 0),
                (Place::Area(1), 0),
                (Place::Area(2), 0),
                (Place::Project(21), 1),
                (Place::Project(20), 1),
            ])
            .collect();
        assert_eq!(places, expected);
        assert_eq!(sidebar_entries(&world, &ctx())[1], SidebarEntry::Spacer, "Inbox stands apart");
    }
}
