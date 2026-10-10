//! A filterable list to choose from: the Move dialog (and global search).
//! Typing filters (every word must appear in the label or hint); ↑/↓, Ctrl-p/Ctrl-n move; Enter picks.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::editor::{EditOutcome, LineEditor};
use crate::domain::sidebar::Place;
use crate::store::Destination;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickValue {
    Destination(Destination),
    /// Go to a place, optionally selecting a task there.
    Goto(Place, Option<i64>),
    /// Filter by a tag (`None` clears the filter).
    Tag(Option<i64>),
    /// A country for holidays: an index into the fetched list (`None` turns holidays off).
    Country(Option<usize>),
    /// A link to open: an index into the links offered.
    Link(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickItem {
    pub label: String,
    /// Dim context shown after the label (e.g. "Area", the project of a heading).
    pub hint: String,
    /// Extra text that matches but is not shown (e.g. notes).
    pub search: String,
    pub value: PickValue,
}

impl PickItem {
    pub fn new(label: impl Into<String>, hint: impl Into<String>, value: PickValue) -> PickItem {
        PickItem { label: label.into(), hint: hint.into(), search: String::new(), value }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickOutcome {
    Continue,
    Chosen(PickValue),
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picker {
    pub title: String,
    pub query: LineEditor,
    items: Vec<PickItem>,
    /// Index into `matches()`.
    pub selected: usize,
}

impl Picker {
    pub fn new(title: &str, items: Vec<PickItem>) -> Picker {
        Picker { title: title.to_string(), query: LineEditor::new(""), items, selected: 0 }
    }

    pub fn matches(&self) -> Vec<&PickItem> {
        let query = self.query.text().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.items
            .iter()
            .filter(|item| {
                let haystack = format!("{} {} {}", item.label, item.hint, item.search).to_lowercase();
                words.iter().all(|w| haystack.contains(w))
            })
            .collect()
    }

    pub fn handle(&mut self, key: KeyEvent) -> PickOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = self.matches().len();
        match key.code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Char('p') if ctrl => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(count.saturating_sub(1)),
            KeyCode::Char('n') if ctrl => self.selected = (self.selected + 1).min(count.saturating_sub(1)),
            _ => match self.query.handle(key) {
                EditOutcome::Submit(_) => {
                    return match self.matches().get(self.selected) {
                        Some(item) => PickOutcome::Chosen(item.value),
                        None => PickOutcome::Continue,
                    };
                }
                EditOutcome::Cancel => return PickOutcome::Cancel,
                EditOutcome::Continue => self.selected = 0,
            },
        }
        PickOutcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, hint: &str, area: i64) -> PickItem {
        PickItem::new(label, hint, PickValue::Destination(Destination::Area(area)))
    }

    fn press(p: &mut Picker, code: KeyCode) -> PickOutcome {
        p.handle(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn filters_by_words_and_picks() {
        let mut p = Picker::new("Move", vec![item("Kitchen", "Home", 1), item("Garden", "Home", 2), item("Taxes", "Work", 3)]);
        for c in "home".chars() {
            press(&mut p, KeyCode::Char(c));
        }
        assert_eq!(p.matches().len(), 2);
        press(&mut p, KeyCode::Down);
        assert_eq!(press(&mut p, KeyCode::Enter), PickOutcome::Chosen(PickValue::Destination(Destination::Area(2))));
        press(&mut p, KeyCode::Char('z'));
        assert_eq!(press(&mut p, KeyCode::Enter), PickOutcome::Continue, "nothing matches");
        assert_eq!(press(&mut p, KeyCode::Esc), PickOutcome::Cancel);
    }
}
