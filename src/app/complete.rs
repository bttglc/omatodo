//! Tab in a typed line: completes the +project, %area or #tag name before the cursor, cycles
//! through the other matches on the next Tab, or takes a did-you-mean name.

use super::editor::LineEditor;
use crate::domain::day::Day;
use crate::domain::parse::DateOrder;
use crate::domain::title::{self, Places};

/// The matches the last Tab offered, so the next Tab shows the following one.
#[derive(Debug, Clone, Default)]
pub struct Completion {
    /// (where the completed word starts, the matches, the one shown)
    cycle: Option<(usize, Vec<String>, usize)>,
}

impl Completion {
    /// A key other than Tab: the next Tab starts over.
    pub fn reset(&mut self) {
        self.cycle = None;
    }

    pub fn complete(&mut self, editor: &mut LineEditor, places: &Places, today: Day, order: DateOrder) {
        let before = editor.before_cursor();
        if let Some((start, choices, shown)) = self.cycle.take()
            && before.get(start..) == Some(choices[shown].as_str())
        {
            let next = (shown + 1) % choices.len();
            editor.replace_before_cursor(start, &choices[next]);
            self.cycle = Some((start, choices, next));
            return;
        }
        let start = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
        let choices = title::completions(&before[start..], places);
        if let Some(first) = choices.first() {
            editor.replace_before_cursor(start, first);
            self.cycle = Some((start, choices, 0));
            return;
        }
        // Nothing to complete here: take a did-you-mean name instead.
        let parsed = title::parse(editor.text(), places, today, order);
        if let Some((new, (name, range))) = parsed.new_names.iter().find_map(|n| n.suggestion.clone().map(|s| (n, s))) {
            let sigil = match new.kind {
                title::SpanKind::Area => '%',
                title::SpanKind::Tag => '#',
                _ => '+',
            };
            editor.replace_range(range, &format!("{sigil}{name}"));
        }
    }
}
