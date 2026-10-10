//! A filterable list to choose from: Move, search, tags, keys, countries, links.
//! Typing filters fuzzily (`crate::fuzzy`): best matches first, matched letters highlighted; with
//! nothing typed the list keeps its order. ↑/↓, Ctrl-p/Ctrl-n move; Enter picks.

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
    /// A key's action, from the keys list (`None`: a reference row).
    Action(Option<crate::keymap::Action>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickItem {
    pub label: String,
    /// Dim context shown after the label (e.g. "Area", the project of a heading).
    pub hint: String,
    /// Extra text that matches but is not shown (e.g. notes).
    pub search: String,
    pub value: PickValue,
    /// Shown dim: there but not for here (keys that don't apply where you are).
    pub muted: bool,
}

impl PickItem {
    pub fn new(label: impl Into<String>, hint: impl Into<String>, value: PickValue) -> PickItem {
        PickItem { label: label.into(), hint: hint.into(), search: String::new(), value, muted: false }
    }
}

/// An item that matches what was typed, with the label's matched characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match<'a> {
    pub item: &'a PickItem,
    pub highlights: Vec<usize>,
}

/// How an item matches the query: each word through its label (full weight, highlighted), else its
/// hint (half), else its hidden text such as notes (a quarter).
fn match_item(query: &str, item: &PickItem) -> Option<(i32, Vec<usize>)> {
    let mut total = 0;
    let mut highlights = Vec::new();
    for word in query.split_whitespace() {
        if let Some((score, positions)) = crate::fuzzy::find(word, &item.label) {
            total += score;
            highlights.extend(positions);
        } else if let Some((score, _)) = crate::fuzzy::find(word, &item.hint) {
            total += score / 2;
        } else {
            total += crate::fuzzy::find(word, &item.search)?.0 / 4;
        }
    }
    highlights.sort_unstable();
    highlights.dedup();
    Some((total, highlights))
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

    /// The items that match what was typed, best first (with nothing typed: all, in order).
    pub fn matches(&self) -> Vec<Match<'_>> {
        let query = self.query.text();
        let mut scored: Vec<(i32, Match<'_>)> = self
            .items
            .iter()
            .filter_map(|item| match_item(query, item).map(|(score, highlights)| (score, Match { item, highlights })))
            .collect();
        // Stable: equal scores keep the list's own order (open before done, recent first…).
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        scored.into_iter().map(|(_, m)| m).collect()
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
                        Some(m) => PickOutcome::Chosen(m.item.value),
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
    fn typed_queries_sort_by_score_empty_keeps_order() {
        let mut p = Picker::new("Move", vec![item("Pick it up", "", 1), item("Kids party tickets", "", 2), item("Kitchen", "", 3)]);
        let labels = |p: &Picker| p.matches().iter().map(|m| m.item.label.clone()).collect::<Vec<_>>();
        assert_eq!(labels(&p), ["Pick it up", "Kids party tickets", "Kitchen"], "nothing typed: the usual order");
        for c in "kit".chars() {
            press(&mut p, KeyCode::Char(c));
        }
        assert_eq!(labels(&p), ["Kitchen", "Kids party tickets", "Pick it up"], "best first");
        assert_eq!(p.matches()[0].highlights, [0, 1, 2]);
        let mut notes = Picker::new("Search", vec![item("Groceries", "", 1), item("Call", "", 2)]);
        notes.items[1].search = "ask about groceries".to_string();
        for c in "groc".chars() {
            press(&mut notes, KeyCode::Char(c));
        }
        assert_eq!(labels(&notes), ["Groceries", "Call"], "a title beats notes");
        assert!(notes.matches()[1].highlights.is_empty(), "nothing to highlight in a title matched through notes");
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
