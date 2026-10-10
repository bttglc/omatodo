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
use crate::domain::task::Start;
use crate::domain::title::{self, ParsedTitle, Places, Schedule};
use crate::domain::when::{placement, When};
use crate::domain::world::World;
use crate::store::{NewTask, Store};

/// A schedule in plain words: "Fri, Oct 16 at 09:00", "Weekdays at 09:30 from Mon, Oct 12 · due
/// Tue, Oct 20". Empty when the schedule says nothing.
pub fn describe(schedule: &Schedule) -> String {
    let day = schedule.when.map(|when| match when {
        When::Today => "Today".to_string(),
        When::Evening => "This Evening".to_string(),
        When::Date(d) => d.format("%a, %b %-d").to_string(),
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
        parts.push(deadline.format("due %a, %b %-d").to_string());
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
}

impl Plan {
    pub fn title(&self) -> &str {
        &self.parsed.title
    }

    /// "Kitchen · Sun, Oct 11 · #errands", "Inbox", "Today at 09:00".
    pub fn destination(&self) -> String {
        let schedule = describe(&self.parsed.schedule);
        let mut parts: Vec<String> = Vec::new();
        match &self.container {
            Some(name) => parts.push(name.clone()),
            None if self.parsed.schedule.when.is_none() => parts.push("Inbox".to_string()),
            None => {}
        }
        parts.extend((!schedule.is_empty()).then_some(schedule));
        parts.extend(self.tags.iter().map(|t| format!("#{t}")));
        parts.join(" · ")
    }
}

/// Reads the line (or the explicit `--when` / `--project` / `--area`) into a plan.
pub fn plan(entry: &Entry, places: &Places, today: Day, order: DateOrder) -> Result<Plan> {
    let mut parsed = match entry.when {
        Some(text) => {
            let mut parsed = title::parse_markers(entry.title, places);
            parsed.schedule = title::schedule(text, today, order).map_err(|e| anyhow!(e))?;
            parsed
        }
        None => title::parse(entry.title, places, today, order),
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
    Ok(Plan { parsed, container, tags })
}

/// The projects, areas and tags markers can name, as the store holds them now.
pub fn places(store: &Store) -> Result<Places> {
    let world = World::new(store.all_tasks()?, store.all_areas()?).with_tags(store.all_tags()?, Vec::new());
    Ok(Places::from_world(&world))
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
pub fn add(store: &Store, entry: &Entry, now: DateTime<Local>, order: DateOrder) -> Result<Plan> {
    let today = now.date_naive();
    let plan = plan(entry, &places(store)?, today, order)?;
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
                line
            }
            Err(e) => e.to_string(),
        }
    }

    /// The line under the input: a hint at the cursor, what the line means, or the legend.
    pub fn help(&self, today: Day) -> Option<title::Help> {
        let text = self.editor.text();
        let meaning = (!text.trim().is_empty()).then(|| self.preview(today));
        title::Help::pick(text, self.editor.before_cursor(), &self.places, meaning)
    }

    /// The recognized parts of the input, for coloring.
    pub fn spans(&self, today: Day) -> Vec<(std::ops::Range<usize>, title::SpanKind)> {
        title::parse(self.editor.text(), &self.places, today, self.order).spans
    }

    pub fn handle(&mut self, key: KeyEvent, store: &Store, now: DateTime<Local>) -> Result<QuickOutcome> {
        if key.code == KeyCode::Esc {
            return Ok(QuickOutcome::Quit);
        }
        match self.editor.handle(key) {
            EditOutcome::Submit(text) if text.trim().is_empty() => Ok(QuickOutcome::Quit),
            EditOutcome::Submit(text) => {
                let added = add(store, &Entry { title: &text, ..Entry::default() }, now, self.order)?;
                Ok(QuickOutcome::Saved(format!("Added \u{201c}{}\u{201d} → {}", added.title(), added.destination())))
            }
            EditOutcome::Cancel => Ok(QuickOutcome::Quit),
            EditOutcome::Continue => Ok(QuickOutcome::Continue),
        }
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
    fn add_returns_destination() {
        let store = Store::in_memory().unwrap();
        assert_eq!(add(&store, &Entry { title: "Buy milk", ..Entry::default() }, now(), DateOrder::default()).unwrap().destination(), "Inbox");
        assert_eq!(add(&store, &Entry { title: "Pay rent tomorrow", ..Entry::default() }, now(), DateOrder::default()).unwrap().destination(), "Sun, Oct 11");
        assert_eq!(add(&store, &Entry { title: "Read", when: Some("tonight 9pm"), ..Entry::default() }, now(), DateOrder::default()).unwrap().destination(), "This Evening at 21:00");
        let titles: Vec<String> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Buy milk", "Pay rent", "Read"]);
        assert!(add(&store, &Entry { title: "x", when: Some("blurp"), ..Entry::default() }, now(), DateOrder::default()).is_err());
    }

    #[test]
    fn quick_app_submits_and_quits() {
        let store = Store::in_memory().unwrap();
        let mut quick = Quick::default();
        for c in "Call mom friday".chars() {
            assert_eq!(quick.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Continue);
        }
        assert_eq!(quick.preview(now().date_naive()), "Call mom → Fri, Oct 16");
        let outcome = quick.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &store, now()).unwrap();
        assert_eq!(outcome, QuickOutcome::Saved("Added \u{201c}Call mom\u{201d} → Fri, Oct 16".to_string()));
        assert_eq!(store.all_tasks().unwrap().len(), 1);

        let mut empty = Quick::default();
        assert_eq!(empty.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Quit);
        assert_eq!(empty.handle(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &store, now()).unwrap(), QuickOutcome::Quit);
    }
}
