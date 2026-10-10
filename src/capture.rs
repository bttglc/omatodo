//! Quick capture: add a to-do from a single line, from the shell (`omagtd add`) or the
//! floating `omagtd quick` window. A trailing date in the title schedules it.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::editor::{EditOutcome, LineEditor};
use crate::domain::day::Day;
use crate::domain::parse::{parse_when_time, split_title_when, DateOrder, Scheduled};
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

/// Adds a to-do (Inbox unless scheduled) and returns where it went.
pub fn add(
    store: &Store,
    title: &str,
    notes: &str,
    when: Option<&str>,
    now: DateTime<Local>,
    order: DateOrder,
) -> Result<String> {
    let today = now.date_naive();
    let (title, scheduled) = resolve(title, when, today, order)?;
    if title.is_empty() {
        return Err(anyhow!("the to-do needs a title"));
    }
    let id = store.insert(NewTask { title, now: now.timestamp(), ..NewTask::default() })?;
    if !notes.is_empty() {
        store.update_notes(id, notes, now.timestamp())?;
    }
    if let Some((when, time)) = scheduled {
        store.apply_placement(id, &placement(when, today), now.timestamp())?;
        if time.is_some() {
            store.set_reminder(id, time, now.timestamp())?;
        }
    }
    Ok(describe(scheduled))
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
}

impl Quick {
    /// "Title → where it goes", for the live preview line.
    pub fn preview(&self, today: Day) -> String {
        let (title, scheduled) = split_title_when(self.editor.text(), today, self.order);
        format!("{title} → {}", describe(scheduled))
    }

    pub fn handle(&mut self, key: KeyEvent, store: &Store, now: DateTime<Local>) -> Result<QuickOutcome> {
        if key.code == KeyCode::Esc {
            return Ok(QuickOutcome::Quit);
        }
        match self.editor.handle(key) {
            EditOutcome::Submit(text) if text.trim().is_empty() => Ok(QuickOutcome::Quit),
            EditOutcome::Submit(text) => {
                let (title, _) = split_title_when(&text, now.date_naive(), self.order);
                let destination = add(store, &text, "", None, now, self.order)?;
                Ok(QuickOutcome::Saved(format!("Added \u{201c}{title}\u{201d} → {destination}")))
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
        assert_eq!(add(&store, "Buy milk", "", None, now(), DateOrder::default()).unwrap(), "Inbox");
        assert_eq!(add(&store, "Pay rent tomorrow", "", None, now(), DateOrder::default()).unwrap(), "Sun, Oct 11");
        assert_eq!(add(&store, "Read", "", Some("tonight 9pm"), now(), DateOrder::default()).unwrap(), "This Evening at 21:00");
        let titles: Vec<String> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Buy milk", "Pay rent", "Read"]);
        assert!(add(&store, "x", "", Some("blurp"), now(), DateOrder::default()).is_err());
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
