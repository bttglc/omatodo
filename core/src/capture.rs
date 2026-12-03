//! Adding a to-do from one line, as every omatodo does it (the terminal's `omatodo add` and quick
//! entry, the phone's capture bar), and editing one's title the same way: markers anywhere, a
//! schedule at the end, a question before anything new is created.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Local};
use crate::domain::day::Day;
use crate::domain::parse::DateOrder;
use crate::domain::repeat;
use crate::domain::sections::SectionKey;
use crate::domain::rules::Ctx;
use crate::domain::task::{Kind, Start, Task};
use crate::domain::title::{self, NewName, ParsedTitle, Places, Schedule, SpanKind};
use crate::domain::when::{placement, When};
use crate::domain::world::World;
use crate::domain::sidebar::Place;
use crate::domain::task::ListId;
use crate::store::{Destination, NewTask, Store, INDEX_STEP};

/// A day as omatodo says it everywhere (as Upcoming does): Today, Tomorrow, a weekday within the
/// next six days, else "Fri, Oct 16".
pub fn day_words(day: Day, today: Day) -> String {
    match (day - today).num_days() {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        2..=6 => day.format("%A").to_string(),
        _ => day.format("%a, %b %-d").to_string(),
    }
}

/// A schedule in plain words: "Tomorrow at 09:00", "Weekdays at 09:30 from Monday · due Friday".
/// Empty when the schedule says nothing.
pub fn describe(schedule: &Schedule, today: Day) -> String {
    let day = schedule.when.map(|when| match when {
        When::Today => "Today".to_string(),
        When::Date(d) => day_words(d, today),
        When::Anytime => "Anytime".to_string(),
        When::Someday => "Someday".to_string(),
        When::Inbox => "Inbox".to_string(),
    });
    let time = schedule.time.map(|t| t.format(" at %H:%M").to_string()).unwrap_or_default();
    let mut parts = Vec::new();
    match (&schedule.repeat, day) {
        (Some(rule), Some(day)) => parts.push(format!("{}{time} from {day}", repeat::describe(rule))),
        (Some(rule), None) => parts.push(format!("{}{time}", repeat::describe(rule))),
        (None, Some(day)) => parts.push(format!("{day}{time}")),
        (None, None) => {}
    }
    if let Some(deadline) = schedule.deadline {
        let words = day_words(deadline, today);
        let words = if (0..=1).contains(&(deadline - today).num_days()) { words.to_lowercase() } else { words };
        parts.push(format!("due {words}"));
    }
    parts.join(" · ")
}

/// One capture: a title that may carry markers and a schedule, plus what the command line can
/// give explicitly instead.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entry<'a> {
    pub title: &'a str,
    pub notes: &'a str,
    /// `--when`: the schedule, instead of one read off the title.
    pub when: Option<&'a str>,
    /// `--project` / `--area`: the container, instead of markers in the title.
    pub project: Option<&'a str>,
    pub area: Option<&'a str>,
}

/// What a capture resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub parsed: ParsedTitle,
    /// The project's or area's name, for messages.
    pub container: Option<String>,
    /// Tag names, for messages.
    pub tags: Vec<String>,
    /// The day dates are said from ("Tomorrow").
    pub today: Day,
}

impl Plan {
    pub fn title(&self) -> &str {
        &self.parsed.title
    }

    /// "Kitchen · Tomorrow · #errands", "Inbox", "Today at 09:00".
    pub fn destination(&self) -> String {
        let schedule = describe(&self.parsed.schedule, self.today);
        let new = |kind: SpanKind| self.parsed.new_names.iter().find(|n| n.kind == kind);
        let mut parts: Vec<String> = Vec::new();
        match (new(SpanKind::Project), new(SpanKind::Area), &self.container) {
            (Some(project), _, _) => parts.push(format!("new project \"{}\"", project.name)),
            (None, Some(area), _) => parts.push(format!("new area \"{}\"", area.name)),
            (None, None, Some(name)) => parts.push(name.clone()),
            (None, None, None) if self.parsed.schedule.when.is_none() => parts.push("Inbox".to_string()),
            (None, None, None) => {}
        }
        parts.extend((!schedule.is_empty()).then_some(schedule));
        parts.extend(self.tags.iter().map(|t| format!("#{t}")));
        parts.extend(self.parsed.new_names.iter().filter(|n| n.kind == SpanKind::Tag).map(|n| format!("new tag \"{}\"", n.name)));
        parts.join(" · ")
    }
}

/// Reads the line (or the explicit `--when` / `--project` / `--area`) into a plan; markers naming
/// nothing are new names to create.
pub fn plan(entry: &Entry, places: &Places, today: Day, order: DateOrder) -> Result<Plan> {
    plan_with(entry, places, today, order, true)
}

/// Like `plan`, with markers naming nothing left as text (when creating was declined).
pub fn plan_keeping_text(entry: &Entry, places: &Places, today: Day, order: DateOrder) -> Result<Plan> {
    plan_with(entry, places, today, order, false)
}

fn resolve_named<'a>(wanted: &str, items: impl Iterator<Item = (i64, &'a str)>) -> Option<i64> {
    let wanted = wanted.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let items: Vec<(i64, String)> = items.map(|(id, name)| (id, name.to_lowercase())).collect();
    if let Some((id, _)) = items.iter().find(|(_, lower)| *lower == wanted) {
        return Some(*id);
    }
    let mut matched: Option<i64> = None;
    for (id, lower) in &items {
        if lower.starts_with(&wanted) {
            if matched.is_some() {
                return None;
            }
            matched = Some(*id);
        }
    }
    matched
}

fn plan_with(entry: &Entry, places: &Places, today: Day, order: DateOrder, allow_new: bool) -> Result<Plan> {
    let mut parsed = match entry.when {
        Some(text) => {
            let mut parsed = title::parse_with(entry.title, places, None, allow_new);
            parsed.schedule = title::schedule(text, today, order).map_err(|e| anyhow!(e))?;
            parsed
        }
        None => title::parse_with(entry.title, places, Some((today, order)), allow_new),
    };
    if let Some(name) = entry.area {
        let id = resolve_named(name, places.areas.iter().map(|(id, n)| (*id, n.as_str())))
            .ok_or_else(|| anyhow!("no area named \u{201c}{name}\u{201d}"))?;
        (parsed.project, parsed.area) = (None, Some(id));
    }
    if let Some(name) = entry.project {
        let id = resolve_named(name, places.projects.iter().map(|(id, n, _)| (*id, n.as_str())))
            .ok_or_else(|| anyhow!("no project named \u{201c}{name}\u{201d}"))?;
        (parsed.project, parsed.area) = (Some(id), None);
    }
    let container = match (parsed.project, parsed.area) {
        (Some(id), _) => places.projects.iter().find(|(p, _, _)| *p == id).map(|(_, name, _)| name.clone()),
        (None, Some(id)) => places.areas.iter().find(|(a, _)| *a == id).map(|(_, name)| name.clone()),
        (None, None) => None,
    };
    let tags = parsed.tags.iter().filter_map(|id| places.tags.iter().find(|(t, _)| t == id)).map(|(_, n)| n.clone()).collect();
    Ok(Plan { parsed, container, tags, today })
}

/// The projects, areas and tags markers can name, as the store holds them now.
pub fn places(store: &Store) -> Result<Places> {
    let world = World::new(store.all_tasks()?, store.all_areas()?).with_tags(store.all_tags()?, Vec::new());
    Ok(Places::from_world(&world))
}

/// "project "Garden work" and tag "outdoor"": the new names, projects first, then areas, then tags.
fn names_text(names: &[NewName]) -> String {
    let kinds = [(SpanKind::Project, "project"), (SpanKind::Area, "area"), (SpanKind::Tag, "tag")];
    let parts: Vec<String> = kinds
        .iter()
        .flat_map(|(kind, noun)| names.iter().filter(move |n| n.kind == *kind).map(move |n| format!("{noun} \"{}\"", n.name)))
        .collect();
    match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The question asked before a line creates something: `Create project "Garden work"?`.
pub fn question(names: &[NewName]) -> String {
    format!("Create {}?", names_text(names))
}

/// Creates what a line names but doesn't exist yet: areas first, then projects (in the line's
/// area, or the new one), then tags. Reading the line again then finds them.
pub fn create_names(store: &Store, parsed: &ParsedTitle, now: i64) -> Result<()> {
    store.in_write_tx(|| {
        let mut area = parsed.area;
        for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Area) {
            area = Some(store.insert_area(&new.name)?);
        }
        let mut next_project_index: Option<i64> = None;
        for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Project) {
            let index = match next_project_index {
                Some(i) => i,
                None => {
                    let last = store.all_tasks()?.iter().filter(|t| t.kind == Kind::Project && t.area == area).map(|t| t.index).max();
                    last.map_or(0, |i| i.saturating_add(10))
                }
            };
            next_project_index = Some(index.saturating_add(10));
            store.insert(NewTask { kind: Kind::Project, title: new.name.clone(), area, start: Start::Anytime, index, now, ..NewTask::default() })?;
        }
        for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Tag) {
            store.insert_tag(&new.name)?;
        }
        Ok(())
    })
}

/// Sets what a schedule says beyond the When day: reminder, deadline and repeat. The repeat is
/// anchored on the task's start date, so call this after placing the task.
pub fn apply_schedule_extras(store: &Store, id: i64, schedule: &Schedule, today: Day, now: i64) -> Result<()> {
    if schedule.time.is_some() {
        store.set_reminder(id, schedule.time, now)?;
    }
    if schedule.deadline.is_some() {
        store.set_deadline(id, schedule.deadline, now)?;
    }
    if let Some(rule) = &schedule.repeat {
        store.set_repeat(id, Some(rule), today, now)?;
    }
    Ok(())
}

/// Adds a to-do (Inbox unless markers or a schedule say otherwise) and returns what was added.
/// When the line names something new, `ask` gets the question: yes creates it, no leaves the
/// markers as text.
pub fn add(store: &Store, entry: &Entry, now: DateTime<Local>, order: DateOrder, ask: &mut dyn FnMut(&str) -> bool) -> Result<Plan> {
    let today = now.date_naive();
    let current_places = places(store)?;
    let initial = plan(entry, &current_places, today, order)?;
    let create = if !initial.parsed.new_names.is_empty() { Some(ask(&question(&initial.parsed.new_names))) } else { None };
    store.in_write_tx(|| {
        let plan = match create {
            Some(true) => {
                create_names(store, &initial.parsed, now.timestamp())?;
                self::plan(entry, &places(store)?, today, order)?
            }
            Some(false) => plan_keeping_text(entry, &current_places, today, order)?,
            None => initial,
        };
        if plan.title().is_empty() {
            return Err(anyhow!("the to-do needs a title"));
        }
        let parsed = &plan.parsed;
        let mut new = NewTask { title: parsed.title.clone(), now: now.timestamp(), ..NewTask::default() };
        if parsed.project.is_some() || parsed.area.is_some() {
            (new.project, new.area, new.start) = (parsed.project, parsed.area, Start::Anytime);
        }
        let id = store.insert(new)?;
        if !entry.notes.is_empty() {
            store.update_notes(id, entry.notes, now.timestamp())?;
        }
        if !plan.tags.is_empty() {
            store.set_task_tags(id, &plan.tags)?;
        }
        if let Some(when) = parsed.schedule.when {
            store.apply_placement(id, &placement(when, today), now.timestamp())?;
        }
        apply_schedule_extras(store, id, &parsed.schedule, today, now.timestamp())?;
        Ok(plan)
    })
}

/// What a line typed in `place` will do, said under it: "→ Kitchen · Tomorrow at 09:00 · #calls";
/// `None` until the line says something beyond a title. A likely typo comes first, as "did you
/// mean Kitchen?" and then `take`, how this app takes it (the terminal's key); with no `take`, the
/// app offers it some other way and the line leaves it out.
pub fn meaning(parsed: &ParsedTitle, place: Place, world: &World, today: Day, take: Option<&str>) -> Option<String> {
    meaning_in(parsed, Some(place), world, today, take)
}

/// What an edited to-do's line will do, said as `meaning` says it; a to-do stays where it is
/// unless the line names a project or area, so no list is named.
pub fn edit_meaning(parsed: &ParsedTitle, world: &World, today: Day, take: Option<&str>) -> Option<String> {
    meaning_in(parsed, None, world, today, take)
}

fn meaning_in(parsed: &ParsedTitle, place: Option<Place>, world: &World, today: Day, take: Option<&str>) -> Option<String> {
    let schedule = describe(&parsed.schedule, today);
    let marked = parsed.project.map(Place::Project).or(parsed.area.map(Place::Area));
    if marked.is_none() && schedule.is_empty() && parsed.tags.is_empty() && parsed.notes.is_empty() && parsed.new_names.is_empty() {
        return None;
    }
    let title = |place| crate::domain::sidebar::place_title(world, place);
    let new = |kind: SpanKind| parsed.new_names.iter().find(|n| n.kind == kind);
    // A likely typo comes first: it is what matters before Enter.
    let mut parts: Vec<String> = match take {
        Some(take) => parsed.new_names.iter().filter_map(|n| n.suggestion.as_ref()).map(|(name, _)| format!("did you mean {name}? {take}")).collect(),
        None => Vec::new(),
    };
    match (new(SpanKind::Project), new(SpanKind::Area), marked) {
        (Some(project), area, marked) => {
            let area = area.map(|a| a.name.clone()).or(marked.map(title));
            parts.push(match area {
                Some(area) => format!("new project \"{}\" in {area}", project.name),
                None => format!("new project \"{}\"", project.name),
            });
        }
        (None, Some(area), _) => parts.push(format!("new area \"{}\"", area.name)),
        (None, None, Some(marked)) => parts.push(title(marked)),
        (None, None, None) if parsed.schedule.when.is_none() => parts.extend(place.map(title)),
        (None, None, None) => {}
    }
    parts.extend((!schedule.is_empty()).then_some(schedule));
    parts.extend(parsed.tags.iter().filter_map(|t| world.tag(*t)).map(|t| format!("#{}", t.title)));
    parts.extend(parsed.new_names.iter().filter(|n| n.kind == SpanKind::Tag).map(|n| format!("new tag \"{}\"", n.name)));
    parts.extend(parsed.notes.iter().cloned());
    Some(format!("→ {}", parts.join(" · ")))
}

/// What adding a line in a list did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    /// The new to-do, and where it went ("Today", "Kitchen · Tomorrow · #calls").
    Task { id: i64, destination: String },
    /// The line names something new: this question comes first (then add again, answering).
    Ask(String),
    /// Nothing to add: an empty title, or a list nothing is added to (Logbook, Trash).
    Nothing,
}

/// Adds the to-do a line describes, typed in `place`: the list decides where it goes (Today:
/// today; Upcoming: tomorrow; Someday: later; a project or area: inside it) unless the line names
/// a project or area; it comes last in its list. A line naming something new is asked about first
/// (`create_new`: `None` asks, `Some(true)` creates it, `Some(false)` keeps the words as text).
/// Where in a list a line is typed, beyond the list itself: under a section (a project or an area in
/// Anytime and Someday, a heading in a project), on a day (Upcoming), and in a list narrowed to a
/// tag, that tag (so what is added stays in view).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spot {
    pub section: Option<SectionKey>,
    pub day: Option<Day>,
    pub tag: Option<i64>,
}

#[allow(clippy::too_many_arguments)]
pub fn add_in(store: &Store, place: Place, spot: &Spot, line: &str, create_new: Option<bool>, today: Day, now: i64, order: DateOrder) -> Result<Added> {
    if matches!(place, Place::List(ListId::Logbook | ListId::Trash)) {
        return Ok(Added::Nothing);
    }
    let ts = now;
    let entry = Entry { title: line, ..Entry::default() };
    store.in_write_tx(|| {
        let mut current_places = places(store)?;
        let mut plan = self::plan(&entry, &current_places, today, order)?;
        if !plan.parsed.new_names.is_empty() {
            match create_new {
                None => return Ok(Added::Ask(question(&plan.parsed.new_names))),
                Some(true) => {
                    create_names(store, &plan.parsed, ts)?;
                    current_places = places(store)?;
                    plan = self::plan(&entry, &current_places, today, order)?;
                }
                Some(false) => plan = plan_keeping_text(&entry, &current_places, today, order)?,
            }
        }
        if plan.title().trim().is_empty() {
            return Ok(Added::Nothing);
        }
        let parsed = &plan.parsed;
        let mut new = NewTask { title: parsed.title.clone(), now: ts, ..NewTask::default() };
        let in_section = |new: &mut NewTask| match spot.section {
            Some(SectionKey::Project(p)) => new.project = Some(p),
            Some(SectionKey::Area(a)) => new.area = Some(a),
            _ => {}
        };
        match place {
            Place::List(ListId::Inbox) => new.start = Start::Inbox,
            Place::List(ListId::Today) => (new.start, new.start_date) = (Start::Anytime, Some(today)),
            Place::List(ListId::Anytime) => {
                new.start = Start::Anytime;
                in_section(&mut new);
            }
            Place::List(ListId::Someday) => {
                new.start = Start::Later;
                in_section(&mut new);
            }
            Place::List(ListId::Upcoming) => {
                let day = spot.day.or(match spot.section {
                    Some(SectionKey::Day(d) | SectionKey::Range(d, _)) => Some(d),
                    _ => None,
                });
                (new.start, new.start_date) = (Start::Later, Some(day.unwrap_or_else(|| today.succ_opt().unwrap_or(today))));
            }
            Place::List(ListId::Logbook | ListId::Trash) => return Ok(Added::Nothing),
            Place::Project(project) => {
                (new.start, new.project) = (Start::Anytime, Some(project));
                if let Some(SectionKey::Heading(h)) = spot.section {
                    new.heading = Some(h);
                }
            }
            Place::Area(area) => (new.start, new.area) = (Start::Anytime, Some(area)),
        }
        // Markers name the container outright; leaving the Inbox makes it Anytime.
        if parsed.project.is_some() || parsed.area.is_some() {
            (new.project, new.area, new.heading) = (parsed.project, parsed.area, None);
            if new.start == Start::Inbox {
                new.start = Start::Anytime;
            }
        }
        let tasks = store.all_tasks()?;
        let (project, area) = (new.project, new.area);
        let last = |of: &dyn Fn(&crate::domain::task::Task) -> Option<i64>| {
            tasks.iter().filter_map(of).max().map_or(0, |m| m.saturating_add(INDEX_STEP))
        };
        new.index = last(&|t| (t.project == project && t.area == area && t.kind == Kind::Todo).then_some(t.index));
        new.today_index = last(&|t| Some(t.today_index));
        let id = store.insert(new)?;
        let mut tags = plan.tags.clone();
        if let Some(tag_id) = spot.tag
            && let Some((_, title)) = current_places.tags.iter().find(|(g, _)| *g == tag_id)
            && !tags.iter().any(|t| t.eq_ignore_ascii_case(title))
        {
            tags.push(title.clone());
        }
        if !tags.is_empty() {
            store.set_task_tags(id, &tags)?;
        }
        if let Some(when) = parsed.schedule.when {
            store.apply_placement(id, &placement(when, today), ts)?;
        }
        apply_schedule_extras(store, id, &parsed.schedule, today, ts)?;
        Ok(Added::Task { id, destination: plan.destination() })
    })
}

/// What saving an edited title did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edited {
    Done,
    /// The line names something new: this question comes first (then edit again, answering).
    Ask(String),
    /// Nothing to save: an empty line, or a task that is gone.
    Nothing,
}

/// Whether a task's edited title is read as a new to-do's line is: an open or done to-do, not a
/// project, heading, repeat template or anything in the Trash (their titles are only text).
pub fn edit_reads_line(task: &Task) -> bool {
    task.kind == Kind::Todo && !task.is_template() && !task.trashed
}

/// Saves a to-do's edited title, read as a new to-do's line is: the title is what is left,
/// `+project` and `%area` move it there, `#tag` adds tags, and a schedule is applied as When
/// applies it. What the line doesn't say stays as it was; markers alone keep the title. A line
/// naming something new is asked about first (`create_new` as in `add_in`).
pub fn edit(store: &Store, id: i64, line: &str, create_new: Option<bool>, today: Day, now: i64, order: DateOrder) -> Result<Edited> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(Edited::Nothing);
    }
    store.in_write_tx(|| {
        let world = load_world(store)?;
        let Some(task) = world.task(id).cloned() else { return Ok(Edited::Nothing) };
        if !edit_reads_line(&task) {
            if line != task.title {
                store.update_title(id, line, now)?;
            }
            return Ok(Edited::Done);
        }
        let entry = Entry { title: line, ..Entry::default() };
        let initial_places = Places::from_world(&world);
        let mut plan = self::plan(&entry, &initial_places, today, order)?;
        if !plan.parsed.new_names.is_empty() {
            match create_new {
                None => return Ok(Edited::Ask(question(&plan.parsed.new_names))),
                Some(true) => {
                    create_names(store, &plan.parsed, now)?;
                    plan = self::plan(&entry, &places(store)?, today, order)?;
                }
                Some(false) => plan = plan_keeping_text(&entry, &initial_places, today, order)?,
            }
        }
        let parsed = &plan.parsed;
        let title = parsed.title.trim();
        if !title.is_empty() && title != task.title {
            store.update_title(id, title, now)?;
        }
        let moved = match (parsed.project, parsed.area) {
            (Some(project), _) if task.project != Some(project) => {
                store.move_task(id, Destination::Project(project), now)?;
                true
            }
            (None, Some(area)) if task.area != Some(area) || task.project.is_some() => {
                store.move_task(id, Destination::Area(area), now)?;
                true
            }
            _ => false,
        };
        if !plan.tags.is_empty() {
            let mut names: Vec<String> = world.tags_of(id).iter().map(|t| t.title.clone()).collect();
            for tag in &plan.tags {
                if !names.iter().any(|n| n.eq_ignore_ascii_case(tag)) {
                    names.push(tag.clone());
                }
            }
            store.set_task_tags(id, &names)?;
        }
        let ctx = Ctx { today, now, log_cutoff: i64::MIN };
        if parsed.schedule.when.is_some()
            || parsed.schedule.time.is_some()
            || parsed.schedule.deadline.is_some()
            || parsed.schedule.repeat.is_some()
        {
            if moved {
                let updated_world = load_world(store)?;
                crate::actions::apply_schedule(store, &updated_world, &ctx, id, &parsed.schedule, now)?;
            } else {
                crate::actions::apply_schedule(store, &world, &ctx, id, &parsed.schedule, now)?;
            }
        }
        Ok(Edited::Done)
    })
}

fn load_world(store: &Store) -> Result<World> {
    Ok(World::new(store.all_tasks()?, store.all_areas()?).with_tags(store.all_tags()?, store.task_tag_links()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::rules::{list_tasks, Ctx};
    use crate::domain::sidebar::Place;
    use crate::domain::task::ListId;

    fn now() -> DateTime<Local> {
        chrono::TimeZone::with_ymd_and_hms(&Local, 2026, 10, 12, 9, 0, 0).unwrap()
    }

    fn titles(store: &Store, list: ListId) -> Vec<String> {
        let world = World::new(store.all_tasks().unwrap(), store.all_areas().unwrap()).with_tags(store.all_tags().unwrap(), store.task_tag_links().unwrap());
        let ctx = Ctx { today: now().date_naive(), now: now().timestamp(), log_cutoff: 0 };
        list_tasks(&world, list, &ctx).into_iter().map(|t| t.title).collect()
    }

    fn add(store: &Store, place: Place, line: &str, create_new: Option<bool>) -> Added {
        add_at(store, place, &Spot::default(), line, create_new)
    }

    fn add_at(store: &Store, place: Place, spot: &Spot, line: &str, create_new: Option<bool>) -> Added {
        add_in(store, place, spot, line, create_new, now().date_naive(), now().timestamp(), DateOrder::YearMonthDay).unwrap()
    }

    fn task(store: &Store, added: Added) -> crate::domain::task::Task {
        let Added::Task { id, .. } = added else { panic!("{added:?}") };
        store.all_tasks().unwrap().into_iter().find(|t| t.id == id).unwrap()
    }

    #[test]
    fn a_line_typed_under_a_section_joins_it() {
        let store = Store::in_memory().unwrap();
        let home = store.insert_area("Home").unwrap();
        let kitchen = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let later = store.insert(NewTask { title: "Later".into(), kind: Kind::Heading, project: Some(kitchen), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let errand = store.all_tags().unwrap().len();
        assert_eq!(errand, 0);
        let in_area = task(&store, add_at(&store, Place::List(ListId::Anytime), &Spot { section: Some(SectionKey::Area(home)), ..Spot::default() }, "Fix door", None));
        assert_eq!(in_area.area, Some(home));
        let in_project = task(&store, add_at(&store, Place::List(ListId::Someday), &Spot { section: Some(SectionKey::Project(kitchen)), ..Spot::default() }, "Paint", None));
        assert_eq!(in_project.project, Some(kitchen));
        let under = task(&store, add_at(&store, Place::Project(kitchen), &Spot { section: Some(SectionKey::Heading(later)), ..Spot::default() }, "Tiles", None));
        assert_eq!(under.heading, Some(later));
        let day = now().date_naive() + chrono::Duration::days(5);
        let on_day = task(&store, add_at(&store, Place::List(ListId::Upcoming), &Spot { day: Some(day), ..Spot::default() }, "Dentist", None));
        assert_eq!(on_day.start_date, Some(day));
        store.set_task_tags(on_day.id, &["errand".to_string()]).unwrap();
        let tag = store.all_tags().unwrap()[0].id;
        let tagged = task(&store, add_at(&store, Place::List(ListId::Anytime), &Spot { tag: Some(tag), ..Spot::default() }, "Stamps", None));
        let world = World::new(store.all_tasks().unwrap(), store.all_areas().unwrap()).with_tags(store.all_tags().unwrap(), store.task_tag_links().unwrap());
        assert!(world.has_tag(&tagged, tag), "a list narrowed to a tag keeps what is added in view");
    }

    #[test]
    fn adding_in_today_lands_today_and_last() {
        let store = Store::in_memory().unwrap();
        for line in ["Call mom", "Buy milk"] {
            assert!(matches!(add(&store, Place::List(ListId::Today), line, None), Added::Task { .. }));
        }
        assert_eq!(titles(&store, ListId::Today), ["Call mom", "Buy milk"]);
        assert!(titles(&store, ListId::Inbox).is_empty());
        assert!(matches!(add(&store, Place::List(ListId::Inbox), "Idea", None), Added::Task { .. }));
        assert_eq!(titles(&store, ListId::Inbox), ["Idea"]);
    }

    #[test]
    fn adding_in_a_project_puts_it_inside_unless_the_line_says() {
        let store = Store::in_memory().unwrap();
        let kitchen = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        store.insert(NewTask { title: "Garden".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let Added::Task { id, .. } = add(&store, Place::Project(kitchen), "Buy tiles", None) else { panic!() };
        assert_eq!(store.all_tasks().unwrap().iter().find(|t| t.id == id).unwrap().project, Some(kitchen));
        let Added::Task { id, destination } = add(&store, Place::Project(kitchen), "Rake leaves +Garden tomorrow", None) else { panic!() };
        assert_ne!(store.all_tasks().unwrap().iter().find(|t| t.id == id).unwrap().project, Some(kitchen));
        assert_eq!(destination, "Garden · Tomorrow");
    }

    #[test]
    fn a_new_name_is_asked_first() {
        let store = Store::in_memory().unwrap();
        assert_eq!(add(&store, Place::List(ListId::Inbox), "Plan trip +Holiday", None), Added::Ask("Create project \"Holiday\"?".into()));
        assert!(store.all_tasks().unwrap().is_empty(), "nothing added before the answer");
        let Added::Task { destination, .. } = add(&store, Place::List(ListId::Inbox), "Plan trip +Holiday", Some(true)) else { panic!() };
        assert_eq!(destination, "Holiday");
        let Added::Task { id, .. } = add(&store, Place::List(ListId::Inbox), "Visit +Rome", Some(false)) else { panic!() };
        assert_eq!(store.all_tasks().unwrap().iter().find(|t| t.id == id).unwrap().title, "Visit +Rome", "kept as text");
    }

    fn edit(store: &Store, id: i64, line: &str, create_new: Option<bool>) -> Edited {
        super::edit(store, id, line, create_new, now().date_naive(), now().timestamp(), DateOrder::YearMonthDay).unwrap()
    }

    fn get(store: &Store, id: i64) -> crate::domain::task::Task {
        store.all_tasks().unwrap().into_iter().find(|t| t.id == id).unwrap()
    }

    fn tag_names(store: &Store, id: i64) -> Vec<String> {
        let world = World::new(store.all_tasks().unwrap(), store.all_areas().unwrap()).with_tags(store.all_tags().unwrap(), store.task_tag_links().unwrap());
        world.tags_of(id).iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn an_edited_line_reads_as_a_new_one() {
        let store = Store::in_memory().unwrap();
        let home = store.insert_area("Home").unwrap();
        let kitchen = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let id = task(&store, add(&store, Place::List(ListId::Inbox), "Buy paint #errand", Some(true))).id;
        assert_eq!(edit(&store, id, "Buy blue paint +Kitchen #shop tomorrow 9am by fri", Some(true)), Edited::Done);
        let edited = get(&store, id);
        assert_eq!(edited.title, "Buy blue paint");
        assert_eq!(edited.project, Some(kitchen));
        assert_eq!(edited.start_date, Some(now().date_naive() + chrono::Duration::days(1)));
        assert_eq!(edited.reminder, chrono::NaiveTime::from_hms_opt(9, 0, 0));
        assert_eq!(edited.deadline, Some(chrono::NaiveDate::from_ymd_opt(2026, 10, 16).unwrap()));
        assert_eq!(tag_names(&store, id), ["errand", "shop"], "tags are added to the ones it has");
        assert_eq!(edit(&store, id, "Buy paint %Home", None), Edited::Done);
        let moved = get(&store, id);
        assert_eq!((moved.project, moved.area), (None, Some(home)));
        assert_eq!(moved.start_date, edited.start_date, "what the line doesn't say stays");
        assert_eq!(moved.deadline, edited.deadline);
        assert_eq!(tag_names(&store, id), ["errand", "shop"]);
    }

    #[test]
    fn an_edited_line_without_markers_only_retitles() {
        let store = Store::in_memory().unwrap();
        let kitchen = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let id = task(&store, add(&store, Place::Project(kitchen), "Tiles fri", None)).id;
        let before = get(&store, id);
        assert_eq!(edit(&store, id, "Buy tiles", None), Edited::Done);
        let after = get(&store, id);
        assert_eq!(after.title, "Buy tiles");
        assert_eq!((after.project, after.start, after.start_date), (before.project, before.start, before.start_date));
        assert_eq!(edit(&store, id, "+Kitchen", None), Edited::Done, "markers alone keep the title");
        assert_eq!(get(&store, id).title, "Buy tiles");
        assert_eq!(edit(&store, id, "   ", None), Edited::Nothing);
        assert_eq!(get(&store, id).title, "Buy tiles");
    }

    #[test]
    fn an_edited_line_naming_something_new_asks_first() {
        let store = Store::in_memory().unwrap();
        let id = task(&store, add(&store, Place::List(ListId::Inbox), "Plan trip", None)).id;
        assert_eq!(edit(&store, id, "Plan trip +Holiday", None), Edited::Ask("Create project \"Holiday\"?".into()));
        assert_eq!(get(&store, id).title, "Plan trip", "nothing changes before the answer");
        assert_eq!(edit(&store, id, "Plan trip +Holiday", Some(true)), Edited::Done);
        let holiday = store.all_tasks().unwrap().into_iter().find(|t| t.title == "Holiday").unwrap().id;
        assert_eq!(get(&store, id).project, Some(holiday));
        assert_eq!(edit(&store, id, "Visit +Rome", Some(false)), Edited::Done);
        assert_eq!(get(&store, id).title, "Visit +Rome", "kept as text");
    }

    #[test]
    fn projects_headings_and_repeats_take_the_line_as_a_title() {
        let store = Store::in_memory().unwrap();
        let kitchen = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let heading = store.insert(NewTask { title: "Later".into(), kind: Kind::Heading, project: Some(kitchen), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        assert_eq!(edit(&store, kitchen, "Kitchen tomorrow", None), Edited::Done);
        assert_eq!(get(&store, kitchen).title, "Kitchen tomorrow");
        assert_eq!(edit(&store, heading, "Soon #x", None), Edited::Done);
        assert_eq!(get(&store, heading).title, "Soon #x");
        let repeat = task(&store, add(&store, Place::List(ListId::Inbox), "Standup", None)).id;
        store.set_repeat(repeat, Some(&repeat::parse_rule("every day").unwrap().unwrap()), now().date_naive(), 2).unwrap();
        let template = store.all_tasks().unwrap().into_iter().find(|t| t.is_template()).unwrap().id;
        assert_eq!(edit(&store, template, "Standup fri", None), Edited::Done);
        assert_eq!(get(&store, template).title, "Standup fri");
    }

    #[test]
    fn an_edits_meaning_names_no_list() {
        let store = Store::in_memory().unwrap();
        let world = load_world(&store).unwrap();
        let read = |line: &str| title::parse(line, &places(&store).unwrap(), now().date_naive(), DateOrder::YearMonthDay);
        assert_eq!(edit_meaning(&read("Buy milk"), &world, now().date_naive(), None), None);
        assert_eq!(edit_meaning(&read("Buy milk tomorrow"), &world, now().date_naive(), None).as_deref(), Some("→ Tomorrow"));
        assert_eq!(edit_meaning(&read("Buy milk #shop"), &world, now().date_naive(), None).as_deref(), Some("→ new tag \"shop\""));
    }

    #[test]
    fn nothing_is_added_to_logbook_or_trash() {
        let store = Store::in_memory().unwrap();
        for list in [ListId::Logbook, ListId::Trash] {
            assert_eq!(add(&store, Place::List(list), "Call mom", None), Added::Nothing);
        }
        assert_eq!(add(&store, Place::List(ListId::Inbox), "   ", None), Added::Nothing);
        assert!(store.all_tasks().unwrap().is_empty());
    }
}
