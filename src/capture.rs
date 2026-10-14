//! Quick entry: the floating `omatodo quick` window. Adding itself is the core's (`capture`).

pub use omatodo_core::capture::*;

use anyhow::Result;
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::complete::Completion;
use crate::app::editor::{EditOutcome, LineEditor};
use crate::domain::day::Day;
use crate::domain::parse::DateOrder;
use crate::domain::title::{self, Places};
use crate::store::Store;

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
    /// Tab completion of the name before the cursor.
    pub completion: Completion,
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
        if key.code == KeyCode::Tab {
            self.completion.complete(&mut self.editor, &self.places, now.date_naive(), self.order);
            return Ok(QuickOutcome::Continue);
        }
        self.completion.reset();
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
    use crate::domain::title::Schedule;
    use crate::domain::when::When;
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
        assert_eq!(add(&store, &Entry { title: "Read", when: Some("tonight 9pm"), ..Entry::default() }, now(), DateOrder::default(), &mut |_| true).unwrap().destination(), "Today at 21:00");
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

    #[test]
    fn tab_completes_and_cycles_names() {
        let store = Store::in_memory().unwrap();
        let places = Places { projects: vec![(1, "Kitchen".into(), None), (2, "Kids".into(), None)], ..Places::default() };
        let mut quick = Quick { places, ..Quick::default() };
        let press = |quick: &mut Quick, code: KeyCode| quick.handle(KeyEvent::new(code, KeyModifiers::NONE), &store, now()).unwrap();
        for c in "Paint +Ki".chars() {
            press(&mut quick, KeyCode::Char(c));
        }
        assert_eq!(press(&mut quick, KeyCode::Tab), QuickOutcome::Continue);
        let first = quick.editor.text().to_string();
        assert!(first == "Paint +Kitchen" || first == "Paint +Kids", "{first}");
        press(&mut quick, KeyCode::Tab);
        assert_ne!(quick.editor.text(), first, "a second Tab shows the next name");
        assert!(["Paint +Kitchen", "Paint +Kids"].contains(&quick.editor.text()));
    }
}
