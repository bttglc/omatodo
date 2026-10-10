//! Normal-mode keys: vim movement plus one-letter actions.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::domain::task::ListId;
use crate::domain::when::When;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Top,
    Bottom,
    FocusSidebar,
    FocusList,
    ToggleFocus,
    Jump(ListId),
    Filter,
    ClearFilter,
    Complete,
    Cancel,
    When(When),
    WhenPrompt,
    EditTitle,
    EditNotes,
    Trash,
    Restore,
    MoveDown,
    MoveUp,
    NewBelow,
    NewAbove,
    LogNow,
    EmptyTrash,
    Help,
    Quit,
    /// Enter: open a project/area, or edit a to-do's title.
    Open,
    Back,
    Move,
    NewProject,
    NewArea,
    NewHeading,
    Deadline,
    EditTags,
    TagFilter,
    Checklist,
    Repeat,
    Search,
    Undo,
    Redo,
    /// `v`: mark or unmark the row (multi-select).
    Mark,
    /// `,`: the settings popup.
    Settings,
    /// `U`: open the links in the selected to-do's notes.
    OpenLinks,
    /// Shift+↓ / Shift+↑: mark this row, move, mark the next.
    ExtendDown,
    ExtendUp,
}

pub fn action_for(key: KeyEvent) -> Option<Action> {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('c') => Some(Action::Quit),
            KeyCode::Char('r') => Some(Action::Redo),
            _ => None,
        };
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let action = match key.code {
        KeyCode::Down if shift => Action::ExtendDown,
        KeyCode::Up if shift => Action::ExtendUp,
        KeyCode::Down => Action::Down,
        KeyCode::Up => Action::Up,
        KeyCode::Tab | KeyCode::BackTab => Action::ToggleFocus,
        KeyCode::Enter => Action::Open,
        KeyCode::Backspace => Action::Back,
        KeyCode::Esc => Action::ClearFilter,
        KeyCode::Delete => Action::Trash,
        KeyCode::Home => Action::Top,
        KeyCode::End => Action::Bottom,
        KeyCode::Left => Action::FocusSidebar,
        KeyCode::Right => Action::FocusList,
        KeyCode::Char(c) => match c {
            'j' => Action::Down,
            'k' => Action::Up,
            'g' => Action::Top,
            'G' => Action::Bottom,
            'h' => Action::FocusSidebar,
            'l' => Action::FocusList,
            '/' => Action::Filter,
            'x' => Action::Complete,
            'X' => Action::Cancel,
            't' => Action::When(When::Today),
            'e' => Action::When(When::Evening),
            'a' => Action::When(When::Anytime),
            's' => Action::When(When::Someday),
            'I' => Action::When(When::Inbox),
            'w' => Action::WhenPrompt,
            'i' => Action::EditTitle,
            'N' => Action::EditNotes,
            'd' => Action::Trash,
            'r' => Action::Restore,
            'J' => Action::MoveDown,
            'K' => Action::MoveUp,
            'n' | 'o' | ' ' => Action::NewBelow,
            'O' => Action::NewAbove,
            'L' => Action::LogNow,
            'm' => Action::Move,
            'P' => Action::NewProject,
            'A' => Action::NewArea,
            'H' => Action::NewHeading,
            '!' => Action::Deadline,
            'T' => Action::EditTags,
            '#' => Action::TagFilter,
            'c' => Action::Checklist,
            'R' => Action::Repeat,
            'F' => Action::Search,
            'u' => Action::Undo,
            'v' => Action::Mark,
            ',' => Action::Settings,
            'U' => Action::OpenLinks,
            'E' => Action::EmptyTrash,
            '?' => Action::Help,
            'q' => Action::Quit,
            '1'..='7' => Action::Jump(ListId::ALL[c as usize - '1' as usize]),
            _ => return None,
        },
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::task::ListId;
    use crate::domain::when::When;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn key(c: char) -> KeyEvent {
        let mods = if c.is_ascii_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
        KeyEvent::new(KeyCode::Char(c), mods)
    }

    fn code(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn keymap_covers_spec_keys() {
        let chars: &[(char, Action)] = &[
            ('j', Action::Down), ('k', Action::Up), ('g', Action::Top), ('G', Action::Bottom),
            ('h', Action::FocusSidebar), ('l', Action::FocusList), ('/', Action::Filter),
            ('x', Action::Complete), ('X', Action::Cancel),
            ('t', Action::When(When::Today)), ('e', Action::When(When::Evening)),
            ('a', Action::When(When::Anytime)), ('s', Action::When(When::Someday)),
            ('I', Action::When(When::Inbox)), ('w', Action::WhenPrompt),
            ('i', Action::EditTitle), ('N', Action::EditNotes), ('d', Action::Trash), ('r', Action::Restore),
            ('J', Action::MoveDown), ('K', Action::MoveUp), ('n', Action::NewBelow), ('o', Action::NewBelow),
            (' ', Action::NewBelow), ('O', Action::NewAbove), ('L', Action::LogNow), ('E', Action::EmptyTrash),
            ('?', Action::Help), ('q', Action::Quit),
            ('1', Action::Jump(ListId::Inbox)), ('2', Action::Jump(ListId::Today)),
            ('3', Action::Jump(ListId::Upcoming)), ('4', Action::Jump(ListId::Anytime)),
            ('5', Action::Jump(ListId::Someday)), ('6', Action::Jump(ListId::Logbook)),
            ('7', Action::Jump(ListId::Trash)),
        ];
        for (c, action) in chars {
            assert_eq!(action_for(key(*c)), Some(*action), "key {c:?}");
        }
        assert_eq!(action_for(code(KeyCode::Down)), Some(Action::Down));
        assert_eq!(action_for(code(KeyCode::Up)), Some(Action::Up));
        assert_eq!(action_for(code(KeyCode::Tab)), Some(Action::ToggleFocus));
        assert_eq!(action_for(code(KeyCode::Enter)), Some(Action::Open));
        assert_eq!(action_for(code(KeyCode::Backspace)), Some(Action::Back));
        for (c, a) in [('m', Action::Move), ('P', Action::NewProject), ('A', Action::NewArea), ('H', Action::NewHeading), ('!', Action::Deadline), ('T', Action::EditTags), ('#', Action::TagFilter), ('c', Action::Checklist)] {
            assert_eq!(action_for(key(c)), Some(a));
        }
        assert_eq!(action_for(code(KeyCode::Esc)), Some(Action::ClearFilter));
        assert_eq!(action_for(code(KeyCode::Delete)), Some(Action::Trash));
        assert_eq!(action_for(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), Some(Action::Quit));
        assert_eq!(action_for(key('z')), None);
        assert_eq!(action_for(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)), None);
    }
}
