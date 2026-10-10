//! Quick capture: add a to-do from a single line, from the shell (`omagtd add`) or the
//! floating `omagtd quick` window. A trailing date in the title schedules it.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::editor::{EditOutcome, LineEditor};
use crate::domain::day::Day;
use crate::domain::markers::{self, Places, Target};
use crate::domain::parse::{parse_when_time, split_title_when, DateOrder, Scheduled};
use crate::domain::task::Start;
use crate::domain::world::World;
use crate::domain::when::{placement, When};
use crate::store::{NewTask, Store};

/// Where a capture lands, as shown to the user: "Inbox", "Today", "Fri, Oct 16 at 09:00".
pub fn describe(scheduled: Option<Scheduled>) -> String {
    let Some((when, time)) = scheduled else { return "Inbox".to_string() };
    let mut text = match when {
        When::Today => "Today".to_string(),
        When::Evening => "This Evening".to_string(),
        When::Date(d) => d.format("%a, %b %-d").to_string(),
        When::Anytime => "Anytime".to_string(),
        When::Someday => "Someday".to_string(),
        When::Inbox => "Inbox".to_string(),
    };
    if let Some(time) = time {
        text.push_str(&time.format(" at %H:%M").to_string());
    }
    text
}

/// The title and schedule a capture line resolves to.
pub fn resolve(title: &str, when: Option<&str>, today: Day, order: DateOrder) -> Result<(String, Option<Scheduled>)> {
    match when {
        Some(text) => Ok((title.trim().to_string(), Some(parse_when_time(text, today, order).map_err(|e| anyhow!(e))?))),
        None => Ok(split_title_when(title, today, order)),
    }
}

/// One capture: a title that may carry `+Project` / `%Area` markers and a trailing date, plus
/// what the command line can give explicitly instead.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entry<'a> {
    pub title: &'a str,
    pub notes: &'a str,
    /// `--when`: the date, instead of one read off the title.
    pub when: Option<&'a str>,
    /// `--project` / `--area`: the container, instead of markers in the title.
    pub project: Option<&'a str>,
    pub area: Option<&'a str>,
}

/// What a capture resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub title: String,
    pub scheduled: Option<Scheduled>,
    pub target: Target,
    /// The project's or area's name, for messages.
    pub container: Option<String>,
}

impl Plan {
    /// "Kitchen · Sun, Oct 11", "Inbox", "Today at 09:00".
    pub fn destination(&self) -> String {
        match (&self.container, self.scheduled) {
            (Some(name), Some(scheduled)) => format!("{name} · {}", describe(Some(scheduled))),
            (Some(name), None) => name.clone(),
            (None, scheduled) => describe(scheduled),
        }
    }
}

/// Resolves markers (or the explicit project/area) first, then the date.
pub fn plan(entry: &Entry, places: &Places, today: Day, order: DateOrder) -> Result<Plan> {
    let marked = markers::resolve(entry.title, places);
    let mut target = marked.target;
    for (name, sigil, noun) in [(entry.area, '%', "area"), (entry.project, '+', "project")] {
        let Some(name) = name else { continue };
        let found = markers::resolve(&format!("{sigil}{name}"), places);
        if found.target == Target::None {
            return Err(anyhow!("no {noun} named \u{201c}{name}\u{201d}"));
        }
        target = found.target;
    }
    let (title, scheduled) = resolve(&marked.title, entry.when, today, order)?;
    let container = match target {
        Target::Project(id) => places.projects.iter().find(|(p, _, _)| *p == id).map(|(_, name, _)| name.clone()),
        Target::Area(id) => places.areas.iter().find(|(a, _)| *a == id).map(|(_, name)| name.clone()),
        Target::None => None,
    };
    Ok(Plan { title, scheduled, target, container })
}

/// The projects and areas markers can name, as the store holds them now.
pub fn places(store: &Store) -> Result<Places> {
    Ok(Places::from_world(&World::new(store.all_tasks()?, store.all_areas()?)))
}

/// Adds a to-do (Inbox unless markers or a date say otherwise) and returns what was added.
pub fn add(store: &Store, entry: &Entry, now: DateTime<Local>, order: DateOrder) -> Result<Plan> {
    let today = now.date_naive();
    let plan = plan(entry, &places(store)?, today, order)?;
    if plan.title.is_empty() {
        return Err(anyhow!("the to-do needs a title"));
    }
    let mut new = NewTask { title: plan.title.clone(), now: now.timestamp(), ..NewTask::default() };
    match plan.target {
        Target::Project(id) => (new.project, new.start) = (Some(id), Start::Anytime),
        Target::Area(id) => (new.area, new.start) = (Some(id), Start::Anytime),
        Target::None => {}
    }
    let id = store.insert(new)?;
    let (notes, scheduled) = (entry.notes, plan.scheduled);
    if !notes.is_empty() {
        store.update_notes(id, notes, now.timestamp())?;
    }
    if let Some((when, time)) = scheduled {
        store.apply_placement(id, &placement(when, today), now.timestamp())?;
        if time.is_some() {
            store.set_reminder(id, time, now.timestamp())?;
        }
    }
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
    /// Projects and areas the line's markers can name.
    pub places: Places,
}

impl Quick {
    /// "Title → where it goes", for the live preview line.
    pub fn preview(&self, today: Day) -> String {
        let entry = Entry { title: self.editor.text(), ..Entry::default() };
        match plan(&entry, &self.places, today, self.order) {
            Ok(plan) => format!("{} → {}", plan.title, plan.destination()),
            Err(e) => e.to_string(),
        }
    }

    pub fn handle(&mut self, key: KeyEvent, store: &Store, now: DateTime<Local>) -> Result<QuickOutcome> {
        if key.code == KeyCode::Esc {
            return Ok(QuickOutcome::Quit);
        }
        match self.editor.handle(key) {
            EditOutcome::Submit(text) if text.trim().is_empty() => Ok(QuickOutcome::Quit),
            EditOutcome::Submit(text) => {
                let added = add(store, &Entry { title: &text, ..Entry::default() }, now, self.order)?;
                Ok(QuickOutcome::Saved(format!("Added \u{201c}{}\u{201d} → {}", added.title, added.destination())))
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
