//! The core's places and list rows, shaped for the phone's screens. What is in a list and in what
//! order is the core's (`view::View::build`, the same as the terminal's); this only says it.

use omatodo_core::domain::day;
use omatodo_core::domain::sections::SectionKey;
use omatodo_core::domain::rules::{open_count, progress, Ctx};
use omatodo_core::domain::sidebar::{place_title, sidebar_entries, Place, SidebarEntry};
use omatodo_core::domain::task::{Kind, ListId, Status, Task};
use omatodo_core::domain::world::World;
use omatodo_core::view::{self, appointment_time, details, shows_notes, today_star, Row, View};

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

/// What a part of a row's details is (the core's `DetailKind`): picks its glyph and color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DetailKind {
    Tags,
    Checklist,
    Repeat,
    Reminder,
    Deadline,
    Due,
    Where,
}

/// One part of the details under a to-do's title, as the terminal shows them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowDetail {
    pub kind: DetailKind,
    pub text: String,
}

/// How far along a project is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

/// What a header stands for, which decides its glyph.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HeaderKind {
    Plain,
    /// A project, with how far along it is.
    Project { done: u32, total: u32 },
    Area,
    Heading,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowView {
    pub kind: RowKind,
    /// The to-do's id (0 for other rows).
    pub id: i64,
    pub title: String,
    /// The details under it: tags, checklist, repeat, reminder, deadline, where it is.
    pub parts: Vec<RowDetail>,
    /// Completed or canceled.
    pub done: bool,
    pub canceled: bool,
    /// In Today, shown in another list (Today's star).
    pub today: bool,
    /// It has notes.
    pub notes: bool,
    /// An appointment's time ("09:30"), shown before its title.
    pub timed: Option<String>,
    pub is_project: bool,
    /// A project row's progress (its pie); none for other rows.
    pub progress: Option<Progress>,
    /// What a header row stands for (`Plain` for other rows).
    pub header: HeaderKind,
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

/// What fills an empty project or area on the phone, after the core's words for it.
fn empty_taps(place: Place, text: &str) -> &'static str {
    if text != view::empty_message(place) {
        return "";
    }
    match place {
        Place::Project(_) => " — tap + to add one",
        Place::Area(_) => " — tap + to add a to-do",
        Place::List(_) => "",
    }
}

fn add_hint(place: Place, world: &World) -> Option<String> {
    match place {
        Place::List(ListId::Logbook | ListId::Trash) => None,
        Place::List(ListId::Upcoming) => Some("Add for tomorrow".to_string()),
        _ => Some(format!("Add to {}", place_title(world, place))),
    }
}

fn parts(task: &Task, place: Place, key: &SectionKey, world: &World, ctx: &Ctx, offset: chrono::FixedOffset) -> Vec<RowDetail> {
    details(task, place, key, world, ctx, offset)
        .into_iter()
        .map(|d| RowDetail {
            kind: match d.kind {
                view::DetailKind::Tags => DetailKind::Tags,
                view::DetailKind::Checklist => DetailKind::Checklist,
                view::DetailKind::Repeat => DetailKind::Repeat,
                view::DetailKind::Reminder => DetailKind::Reminder,
                view::DetailKind::Deadline => DetailKind::Deadline,
                view::DetailKind::Due => DetailKind::Due,
                view::DetailKind::Where => DetailKind::Where,
            },
            text: d.text,
        })
        .collect()
}

fn header_kind(key: &SectionKey, world: &World) -> HeaderKind {
    match key {
        SectionKey::Project(id) => {
            let (done, total) = progress(world, *id);
            HeaderKind::Project { done: done as u32, total: total as u32 }
        }
        SectionKey::Area(_) => HeaderKind::Area,
        SectionKey::Heading(_) => HeaderKind::Heading,
        _ => HeaderKind::Plain,
    }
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
                parts: Vec::new(),
                done: false,
                canceled: false,
                today: false,
                notes: false,
                timed: None,
                is_project: false,
                progress: None,
                header: HeaderKind::Plain,
                drop_below: below.clone(),
            };
            match row {
                Row::Header(title, key) => {
                    below = match key {
                        SectionKey::Heading(id) => Insert::Heading { id },
                        SectionKey::Day(d) | SectionKey::Range(d, _) => Insert::Day { day: day::to_text(d) },
                        _ => below.clone(),
                    };
                    RowView { header: header_kind(&key, world), ..plain(RowKind::Header, title, &below) }
                }
                Row::Empty(text) => {
                    let said = format!("{text}{}", empty_taps(place, &text));
                    plain(RowKind::Empty, said, &below)
                }
                Row::Info(text) => plain(RowKind::Info, text, &below),
                Row::Task(task, key) => {
                    below = Insert::After { id: task.id };
                    RowView {
                        kind: RowKind::Task,
                        id: task.id,
                        parts: parts(&task, place, &key, world, ctx, offset),
                        done: task.status != Status::Open,
                        canceled: task.status == Status::Canceled,
                        today: today_star(&task, place, ctx),
                        notes: shows_notes(&task),
                        timed: appointment_time(&task).map(|t| t.format("%H:%M").to_string()),
                        is_project: task.kind == Kind::Project,
                        progress: (task.kind == Kind::Project).then(|| {
                            let (done, total) = progress(world, task.id);
                            Progress { done: done as u32, total: total as u32 }
                        }),
                        header: HeaderKind::Plain,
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
