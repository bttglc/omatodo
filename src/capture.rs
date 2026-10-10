//! Quick capture: add a to-do from a single line, from the shell (`omagtd add`) or the
//! floating `omagtd quick` window. The line is read like a title typed in the app: markers
//! anywhere, a schedule at the end.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::editor::{EditOutcome, LineEditor};
use crate::domain::day::Day;
use crate::domain::parse::DateOrder;
use crate::domain::repeat;
use crate::domain::task::{Kind, Start};
use crate::domain::title::{self, NewName, ParsedTitle, Places, Schedule, SpanKind};
use crate::domain::when::{placement, When};
use crate::domain::world::World;
use crate::store::{NewTask, Store};

/// A day as omagtd says it everywhere (as Upcoming does): Today, Tomorrow, a weekday within the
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
        When::Evening => "This Evening".to_string(),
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

fn plan_with(entry: &Entry, places: &Places, today: Day, order: DateOrder, allow_new: bool) -> Result<Plan> {
    let mut parsed = match entry.when {
        Some(text) => {
            let mut parsed = title::parse_with(entry.title, places, None, allow_new);
            parsed.schedule = title::schedule(text, today, order).map_err(|e| anyhow!(e))?;
            parsed
        }
        None => title::parse_with(entry.title, places, Some((today, order)), allow_new),
    };
    for (name, sigil, noun) in [(entry.area, '%', "area"), (entry.project, '+', "project")] {
        let Some(name) = name else { continue };
        let found = title::parse_markers(&format!("{sigil}{name}"), places);
        match (found.project, found.area) {
            (Some(project), _) => (parsed.project, parsed.area) = (Some(project), None),
            (None, Some(area)) => (parsed.project, parsed.area) = (None, Some(area)),
            (None, None) => return Err(anyhow!("no {noun} named \u{201c}{name}\u{201d}")),
        }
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
    let mut area = parsed.area;
    for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Area) {
        area = Some(store.insert_area(&new.name)?);
    }
    for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Project) {
        let last = store.all_tasks()?.iter().filter(|t| t.kind == Kind::Project && t.area == area).map(|t| t.index).max();
        let index = last.map_or(0, |i| i + 10);
        store.insert(NewTask { kind: Kind::Project, title: new.name.clone(), area, start: Start::Anytime, index, now, ..NewTask::default() })?;
    }
    for new in parsed.new_names.iter().filter(|n| n.kind == SpanKind::Tag) {
        store.insert_tag(&new.name)?;
    }
    Ok(())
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
    let mut plan = plan(entry, &places(store)?, today, order)?;
    if !plan.parsed.new_names.is_empty() {
        if ask(&question(&plan.parsed.new_names)) {
            create_names(store, &plan.parsed, now.timestamp())?;
            plan = self::plan(entry, &places(store)?, today, order)?;
        } else {
            plan = plan_keeping_text(entry, &places(store)?, today, order)?;
        }
    }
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickOutcome {
    Continue,
    Saved(String),
    Quit,
}

/// State of the one-line quick-entry window.
#[derive(Debug, Clone, Default)]
pub struct Quick {
    pub editor: LineEditor,
    /// How numeric dates in the line are read.
    pub order: DateOrder,
    /// Projects, areas and tags the line's markers can name.
    pub places: Places,
    /// Enter was pressed on a line that creates something; the next Enter creates it.
    pub asking: bool,
}

impl Quick {
    /// "Title → where it goes", for the live preview line.
    pub fn preview(&self, today: Day) -> String {
        let entry = Entry { title: self.editor.text(), ..Entry::default() };
        match plan(&entry, &self.places, today, self.order) {
            Ok(plan) => {
                let mut line = format!("{} → {}", plan.title(), plan.destination());
                for note in &plan.parsed.notes {
                    line.push_str(&format!(" · {note}"));
                }
                for (name, _) in plan.parsed.new_names.iter().filter_map(|n| n.suggestion.as_ref()) {
                    line.push_str(&format!(" · did you mean {name}?"));
                }
                line
            }
            Err(e) => e.to_string(),
        }
    }

    /// The line under the input: a hint at the cursor, what the line means, or the legend.
    pub fn help(&self, today: Day) -> title::Help {
        let entry = Entry { title: self.editor.text(), ..Entry::default() };
        let names = plan(&entry, &self.places, today, self.order).map(|p| p.parsed.new_names).unwrap_or_default();
        if self.asking && !names.is_empty() {
            return title::Help::Question(question(&names));
        }
        let meaning = (!self.editor.text().trim().is_empty()).then(|| self.preview(today));
        title::Help::pick(self.editor.before_cursor(), &self.places, meaning)
    }

    /// The recognized parts of the input, for coloring.
    pub fn spans(&self, today: Day) -> Vec<(std::ops::Range<usize>, title::SpanKind)> {
        title::parse(self.editor.text(), &self.places, today, self.order).spans
    }

    pub fn handle(&mut self, key: KeyEvent, store: &Store, now: DateTime<Local>) -> Result<QuickOutcome> {
        // The question waits for Enter; Esc goes back to the line, any other key is typed.
        if std::mem::take(&mut self.asking) {
            match key.code {
                KeyCode::Enter => return self.save(store, now, true),
                KeyCode::Esc => return Ok(QuickOutcome::Continue),
                _ => {}
            }
        }
        if key.code == KeyCode::Esc {
            return Ok(QuickOutcome::Quit);
        }
        match self.editor.handle(key) {
            EditOutcome::Submit(text) if text.trim().is_empty() => Ok(QuickOutcome::Quit),
            EditOutcome::Submit(text) => {
                let entry = Entry { title: &text, ..Entry::default() };
                if !plan(&entry, &self.places, now.date_naive(), self.order)?.parsed.new_names.is_empty() {
                    self.asking = true;
                    return Ok(QuickOutcome::Continue);
                }
                self.save(store, now, false)
            }
            EditOutcome::Cancel => Ok(QuickOutcome::Quit),
            EditOutcome::Continue => Ok(QuickOutcome::Continue),
        }
    }

    /// Pasted text goes into the line; a changed line is asked about again.
    pub fn paste(&mut self, text: &str) {
        self.asking = false;
        self.editor.paste(text);
    }

    fn save(&mut self, store: &Store, now: DateTime<Local>, create: bool) -> Result<QuickOutcome> {
        let entry = Entry { title: self.editor.text(), ..Entry::default() };
        let added = add(store, &entry, now, self.order, &mut |_| create)?;
        Ok(QuickOutcome::Saved(format!("Added \u{201c}{}\u{201d} → {}", added.title(), added.destination())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use chrono::{Local, TimeZone};
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn now() -> chrono::DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, 10, 10, 0, 0).single().unwrap()
    }

    #[test]
    fn dates_read_the_same_everywhere() {
        use chrono::Duration;
        let today = now().date_naive(); // Saturday, Oct 10
        let on = |days: i64| Some(When::Date(today + Duration::days(days)));
        let at = |when: Option<When>, h| describe(&Schedule { when, time: chrono::NaiveTime::from_hms_opt(h, 0, 0), ..Schedule::default() }, today);
        let when = |when: Option<When>| describe(&Schedule { when, ..Schedule::default() }, today);
        assert_eq!(when(Some(When::Today)), "Today");
        assert_eq!(when(Some(When::Evening)), "This Evening");
        assert_eq!(when(on(1)), "Tomorrow");
        assert_eq!(at(on(1), 9), "Tomorrow at 09:00");
        assert_eq!(when(on(2)), "Monday");
        assert_eq!(when(on(6)), "Friday");
        assert_eq!(when(on(7)), "Sat, Oct 17", "a week out: the date");
        assert_eq!(when(on(22)), "Sun, Nov 1", "across a month end");
        let due = |days: i64| describe(&Schedule { deadline: Some(today + Duration::days(days)), ..Schedule::default() }, today);
        assert_eq!((due(0), due(1), due(3), due(-2)), ("due today".to_string(), "due tomorrow".to_string(), "due Tuesday".to_string(), "due Thu, Oct 8".to_string()));
        let weekdays = crate::domain::repeat::parse_rule("weekdays").unwrap();
        assert_eq!(describe(&Schedule { when: on(2), repeat: weekdays, ..Schedule::default() }, today), "Weekdays from Monday");
    }

    #[test]
    fn add_returns_destination() {
        let store = Store::in_memory().unwrap();
        assert_eq!(add(&store, &Entry { title: "Buy milk", ..Entry::default() }, now(), DateOrder::default(), &mut |_| true).unwrap().destination(), "Inbox");
        assert_eq!(add(&store, &Entry { title: "Pay rent tomorrow", ..Entry::default() }, now(), DateOrder::default(), &mut |_| true).unwrap().destination(), "Tomorrow");
        assert_eq!(add(&store, &Entry { title: "Read", when: Some("tonight 9pm"), ..Entry::default() }, now(), DateOrder::default(), &mut |_| true).unwrap().destination(), "This Evening at 21:00");
        let titles: Vec<String> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Buy milk", "Pay rent", "Read"]);
        assert!(add(&store, &Entry { title: "x", when: Some("blurp"), ..Entry::default() }, now(), DateOrder::default(), &mut |_| true).is_err());
    }

    #[test]
    fn add_asks_before_creating() {
        let store = Store::in_memory().unwrap();
        let entry = Entry { title: "Fix fence +Garden work tomorrow", ..Entry::default() };
        let mut asked = Vec::new();
        let kept = add(&store, &entry, now(), DateOrder::default(), &mut |q| {
            asked.push(q.to_string());
            false
        })
        .unwrap();
        assert_eq!(asked, ["Create project \"Garden work\"?"]);
        assert_eq!((kept.title(), kept.parsed.notes.as_slice()), ("Fix fence +Garden work", &["no project \"Garden\"".to_string()][..]));
        assert!(!store.all_tasks().unwrap().iter().any(|t| t.title == "Garden work"), "no means nothing is created");

        let added = add(&store, &entry, now(), DateOrder::default(), &mut |_| true).unwrap();
        assert_eq!((added.title(), added.destination()), ("Fix fence", "Garden work · Tomorrow".to_string()));
        let tasks = store.all_tasks().unwrap();
        let garden = tasks.iter().find(|t| t.title == "Garden work").unwrap();
        assert_eq!(tasks.iter().find(|t| t.title == "Fix fence").unwrap().project, Some(garden.id));
    }

    #[test]
    fn quick_app_submits_and_quits() {
        let store = Store::in_memory().unwrap();
        let mut quick = Quick::default();
        for c in "Call mom friday".chars() {
            assert_eq!(quick.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Continue);
        }
        assert_eq!(quick.preview(now().date_naive()), "Call mom → Friday");
        let outcome = quick.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &store, now()).unwrap();
        assert_eq!(outcome, QuickOutcome::Saved("Added \u{201c}Call mom\u{201d} → Friday".to_string()));
        assert_eq!(store.all_tasks().unwrap().len(), 1);

        let mut empty = Quick::default();
        assert_eq!(empty.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Quit);
        assert_eq!(empty.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Quit);
    }
}
