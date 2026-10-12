//! The core's places and list rows, shaped for the phone's screens. What is in a list and in what
//! order is the core's (`view::View::build`, the same as the terminal's); this only says it.

use omagtd_core::capture::day_words;
use omagtd_core::domain::day::{self, Day};
use omagtd_core::domain::sections::SectionKey;
use omagtd_core::domain::rules::{open_count, progress, Ctx};
use omagtd_core::domain::sidebar::{place_title, sidebar_entries, Place, SidebarEntry};
use omagtd_core::domain::task::{Kind, ListId, Status, Task};
use omagtd_core::domain::world::World;
use omagtd_core::view::{Row, View};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlaceRow {
    /// `inbox`, `today`, … or `project:<id>`, `area:<id>`.
    pub id: String,
    pub title: String,
    /// Open to-dos (lists that show a count, and projects).
    pub count: u32,
    /// A project's completed to-dos (how far along it is, with `count`); 0 elsewhere.
    pub done: u32,
    /// Projects under an area are 1.
    pub depth: u8,
    /// The area the row belongs to: an area's own id, a project's area; none for lists and
    /// projects without one (where a project dropped below this row goes).
    pub area: Option<i64>,
    /// A new group starts here (a gap above it).
    pub group_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RowKind {
    Header,
    Task,
    Empty,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowView {
    pub kind: RowKind,
    /// The to-do's id (0 for other rows).
    pub id: i64,
    pub title: String,
    /// The dim line under it: project or area, tags, deadline.
    pub detail: String,
    pub done: bool,
    /// A timed to-do's time ("09:30"), shown before its title.
    pub timed: Option<String>,
    pub is_project: bool,
    /// Where a new to-do dropped just below this row goes.
    pub drop_below: Insert,
}

/// Where a new to-do goes in its list (where the + button was dropped).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Insert {
    End,
    Top,
    /// Right after this to-do, in its heading (a project) or on its day (Upcoming).
    After { id: i64 },
    /// First under this heading.
    Heading { id: i64 },
    /// First on this day (Upcoming), as `YYYY-MM-DD`.
    Day { day: String },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ListScreen {
    pub place: String,
    pub title: String,
    /// The capture bar's placeholder ("Add to Today"); none where nothing can be added.
    pub add_hint: Option<String>,
    /// The tag the list is narrowed to (its name), if any.
    pub tag: Option<String>,
    pub rows: Vec<RowView>,
}

pub fn place_id(place: Place) -> String {
    match place {
        Place::List(list) => list.title().to_lowercase(),
        Place::Project(id) => format!("project:{id}"),
        Place::Area(id) => format!("area:{id}"),
    }
}

pub fn parse_place(id: &str) -> Option<Place> {
    if let Some(list) = ListId::ALL.into_iter().find(|l| l.title().eq_ignore_ascii_case(id)) {
        return Some(Place::List(list));
    }
    let (kind, number) = id.split_once(':')?;
    let number: i64 = number.parse().ok()?;
    match kind {
        "project" => Some(Place::Project(number)),
        "area" => Some(Place::Area(number)),
        _ => None,
    }
}

pub fn places(world: &World, ctx: &Ctx) -> Vec<PlaceRow> {
    let mut rows = Vec::new();
    let mut gap = false;
    for entry in sidebar_entries(world, ctx) {
        match entry {
            SidebarEntry::Spacer => gap = true,
            SidebarEntry::Place(place, depth) => {
                let (count, done) = match place {
                    Place::List(list @ (ListId::Inbox | ListId::Today)) => (open_count(world, list, ctx), 0),
                    Place::Project(id) => {
                        let (done, total) = progress(world, id);
                        (total.saturating_sub(done), done)
                    }
                    _ => (0, 0),
                };
                let area = match place {
                    Place::Area(id) => Some(id),
                    Place::Project(id) => world.task(id).and_then(|p| p.area),
                    Place::List(_) => None,
                };
                rows.push(PlaceRow { id: place_id(place), title: place_title(world, place), count: count as u32, done: done as u32, depth, area, group_start: gap });
                gap = false;
            }
        }
    }
    rows
}

fn add_hint(place: Place, world: &World) -> Option<String> {
    match place {
        Place::List(ListId::Logbook | ListId::Trash) => None,
        Place::List(ListId::Upcoming) => Some("Add for tomorrow".to_string()),
        _ => Some(format!("Add to {}", place_title(world, place))),
    }
}

/// The dim line under a to-do: where it is (unless that is the list shown), its tags, its deadline.
fn detail(task: &Task, place: Place, world: &World, today: Day) -> String {
    let mut parts: Vec<String> = Vec::new();
    match (task.project, task.area) {
        (Some(project), _) if place != Place::Project(project) => parts.push(place_title(world, Place::Project(project))),
        (None, Some(area)) if place != Place::Area(area) => parts.push(place_title(world, Place::Area(area))),
        _ => {}
    }
    parts.extend(world.tags_of(task.id).iter().map(|t| format!("#{}", t.title)));
    if let Some(deadline) = task.deadline {
        let words = day_words(deadline, today);
        let words = if (0..=1).contains(&(deadline - today).num_days()) { words.to_lowercase() } else { words };
        parts.push(format!("due {words}"));
    }
    parts.join(" · ")
}

pub fn screen(place: Place, tag: Option<i64>, world: &World, ctx: &Ctx, offset: chrono::FixedOffset) -> ListScreen {
    let view = View::build(place, world, ctx, offset, "", tag, &[]);
    let mut below = Insert::Top;
    let rows = view
        .rows
        .into_iter()
        .map(|row| {
            let plain = |kind, title, below: &Insert| RowView {
                kind,
                id: 0,
                title,
                detail: String::new(),
                done: false,
                timed: None,
                is_project: false,
                drop_below: below.clone(),
            };
            match row {
                Row::Header(title, key) => {
                    below = match key {
                        SectionKey::Heading(id) => Insert::Heading { id },
                        SectionKey::Day(d) | SectionKey::Range(d, _) => Insert::Day { day: day::to_text(d) },
                        _ => below.clone(),
                    };
                    plain(RowKind::Header, title, &below)
                }
                Row::Empty(text) => plain(RowKind::Empty, text, &below),
                Row::Info(text) => plain(RowKind::Info, text, &below),
                Row::Task(task, _) => {
                    below = Insert::After { id: task.id };
                    RowView {
                        kind: RowKind::Task,
                        id: task.id,
                        detail: detail(&task, place, world, ctx.today),
                        done: task.status != Status::Open,
                        timed: task.reminder.map(|t| t.format("%H:%M").to_string()),
                        is_project: task.kind == Kind::Project,
                        title: task.title,
                        drop_below: below.clone(),
                    }
                }
            }
        })
        .collect();
    let tag = tag.and_then(|t| world.tag(t)).map(|t| t.title.clone());
    ListScreen { place: place_id(place), title: place_title(world, place), add_hint: add_hint(place, world), tag, rows }
}
