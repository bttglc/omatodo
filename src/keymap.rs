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

/// One row of the keys list (`?`): the key as shown, what it does, and the action it runs
/// (`None` for reference rows such as typing syntax).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyRow {
    pub keys: &'static str,
    pub what: &'static str,
    pub action: Option<Action>,
}

const fn row(keys: &'static str, what: &'static str, action: Action) -> KeyRow {
    KeyRow { keys, what, action: Some(action) }
}

const fn note(keys: &'static str, what: &'static str) -> KeyRow {
    KeyRow { keys, what, action: None }
}

/// Every key, once: the keys list shows it and runs it; a test checks each key maps to its action.
pub const KEYS: &[KeyRow] = &[
    row("x", "Complete (again to reopen)", Action::Complete),
    row("X", "Cancel (again to reopen)", Action::Cancel),
    row("t", "Today", Action::When(When::Today)),
    row("a", "Anytime", Action::When(When::Anytime)),
    row("s", "Someday", Action::When(When::Someday)),
    row("I", "Back to the Inbox", Action::When(When::Inbox)),
    row("w", "When… (fri 9am, every mon 7am)", Action::WhenPrompt),
    row("!", "Deadline…", Action::Deadline),
    row("R", "Repeat… (daily, every mon,thu)", Action::Repeat),
    row("T", "Tags…", Action::EditTags),
    row("i", "Edit the title", Action::EditTitle),
    row("N", "Notes", Action::EditNotes),
    row("c", "Checklist", Action::Checklist),
    row("m", "Move to…", Action::Move),
    row("K", "Move up", Action::MoveUp),
    row("J", "Move down", Action::MoveDown),
    row("v", "Mark (several at once)", Action::Mark),
    row("Shift ↓ ↑", "Mark this row and the next", Action::ExtendDown),
    row("U", "Open the links in the notes", Action::OpenLinks),
    row("d", "Move to the Trash", Action::Trash),
    row("r", "Restore from the Trash", Action::Restore),
    row("n o Space", "New to-do below", Action::NewBelow),
    row("O", "New to-do above", Action::NewAbove),
    row("P", "New project", Action::NewProject),
    row("A", "New area", Action::NewArea),
    row("H", "New heading", Action::NewHeading),
    row("1", "Go to Inbox", Action::Jump(ListId::Inbox)),
    row("2", "Go to Today", Action::Jump(ListId::Today)),
    row("3", "Go to Upcoming", Action::Jump(ListId::Upcoming)),
    row("4", "Go to Anytime", Action::Jump(ListId::Anytime)),
    row("5", "Go to Someday", Action::Jump(ListId::Someday)),
    row("6", "Go to Logbook", Action::Jump(ListId::Logbook)),
    row("7", "Go to Trash", Action::Jump(ListId::Trash)),
    row("F", "Find anything", Action::Search),
    row("/", "Filter this list", Action::Filter),
    row("#", "Filter by tag", Action::TagFilter),
    row("Esc", "Clear the marks, then the filter", Action::ClearFilter),
    row("Enter", "Open a project or area · edit a to-do", Action::Open),
    row("Backspace", "Back", Action::Back),
    row("L", "Log completed now", Action::LogNow),
    row("E", "Empty the Trash", Action::EmptyTrash),
    row("u", "Undo", Action::Undo),
    row("Ctrl-r", "Redo", Action::Redo),
    row(",", "Settings", Action::Settings),
    row("q", "Quit", Action::Quit),
    note("j k ↓ ↑", "Next / previous"),
    note("g G", "Top / bottom"),
    note("h l Tab", "Sidebar / list"),
    note("+name %name", "In a new to-do: a project / an area (new ones ask first)"),
    note("#name", "In a new to-do: a tag"),
    note("Tab", "While typing: complete a name, or take \"did you mean\""),
    note("Esc Esc", "While typing: discard what you typed"),
    note("Paste", "In a list: a to-do per line"),
    note("?", "This list (Esc or ? closes)"),
];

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

    /// The key event a row's key label stands for (its first key: "j k" → j).
    fn key_of(label: &str) -> KeyEvent {
        let first = label.split("  ").next().unwrap().split(' ').next().unwrap();
        match first {
            "Enter" => code(KeyCode::Enter),
            "Backspace" => code(KeyCode::Backspace),
            "Esc" => code(KeyCode::Esc),
            "Tab" => code(KeyCode::Tab),
            "Shift" if label.contains('↓') => KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT),
            "Shift" => KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT),
            "Ctrl-r" => KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            other => key(other.chars().next().unwrap()),
        }
    }

    #[test]
    fn every_key_row_maps_to_its_action() {
        let mut acting = 0;
        for row in KEYS {
            if let Some(action) = row.action {
                assert_eq!(action_for(key_of(row.keys)), Some(action), "{:?} says {:?}", row.keys, row.what);
                acting += 1;
            }
        }
        assert!(acting >= 40, "{acting} rows act");
        assert!(KEYS.iter().any(|r| r.action.is_none() && r.keys.contains("+name")), "typing syntax is listed too");
    }

    #[test]
    fn e_is_free() {
        assert_eq!(action_for(key('e')), None, "there is no This Evening");
        assert!(KEYS.iter().all(|r| !r.what.contains("Evening")));
    }

    #[test]
    fn keymap_covers_spec_keys() {
        let chars: &[(char, Action)] = &[
            ('j', Action::Down), ('k', Action::Up), ('g', Action::Top), ('G', Action::Bottom),
            ('h', Action::FocusSidebar), ('l', Action::FocusList), ('/', Action::Filter),
            ('x', Action::Complete), ('X', Action::Cancel),
            ('t', Action::When(When::Today)),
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
