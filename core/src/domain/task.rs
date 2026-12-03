//! The to-do model: what a task is, when it starts and how it ends (see `docs/list-rules.md`).

use super::day::Day;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Open,
    Canceled,
    Completed,
}

impl Status {
    pub fn code(self) -> i64 {
        match self {
            Status::Open => 0,
            Status::Canceled => 2,
            Status::Completed => 3,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Status::Open),
            2 => Some(Status::Canceled),
            3 => Some(Status::Completed),
            _ => None,
        }
    }
}

/// When a task starts: not decided (Inbox), now (Anytime) or later (Someday, or a scheduled date).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Start {
    #[default]
    Inbox,
    Anytime,
    Later,
}

impl Start {
    pub fn code(self) -> i64 {
        match self {
            Start::Inbox => 0,
            Start::Anytime => 1,
            Start::Later => 2,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Start::Inbox),
            1 => Some(Start::Anytime),
            2 => Some(Start::Later),
            _ => None,
        }
    }
}

/// What a row is: a to-do, a project, or a heading inside a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Kind {
    #[default]
    Todo,
    Project,
    Heading,
}

impl Kind {
    pub fn code(self) -> i64 {
        match self {
            Kind::Todo => 0,
            Kind::Project => 1,
            Kind::Heading => 2,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Kind::Todo),
            1 => Some(Kind::Project),
            2 => Some(Kind::Heading),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListId {
    Inbox,
    Today,
    Upcoming,
    Anytime,
    Someday,
    Logbook,
    Trash,
}

impl ListId {
    pub const ALL: [ListId; 7] = [
        ListId::Inbox,
        ListId::Today,
        ListId::Upcoming,
        ListId::Anytime,
        ListId::Someday,
        ListId::Logbook,
        ListId::Trash,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ListId::Inbox => "Inbox",
            ListId::Today => "Today",
            ListId::Upcoming => "Upcoming",
            ListId::Anytime => "Anytime",
            ListId::Someday => "Someday",
            ListId::Logbook => "Logbook",
            ListId::Trash => "Trash",
        }
    }

    /// Position in the sidebar and jump key (1-7).
    pub fn number(self) -> u8 {
        match self {
            ListId::Inbox => 1,
            ListId::Today => 2,
            ListId::Upcoming => 3,
            ListId::Anytime => 4,
            ListId::Someday => 5,
            ListId::Logbook => 6,
            ListId::Trash => 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub notes: String,
    pub status: Status,
    pub start: Start,
    pub start_date: Option<Day>,
    pub index: i64,
    pub today_index: i64,
    /// Unix seconds when the task was completed or canceled.
    pub stop_time: Option<i64>,
    pub trashed: bool,
    pub created: i64,
    pub modified: i64,
    /// Containing project (also set for to-dos under one of its headings).
    pub project: Option<i64>,
    /// Containing area, for loose to-dos and projects (to-dos in a project inherit it).
    pub area: Option<i64>,
    /// Heading within `project`.
    pub heading: Option<i64>,
    pub deadline: Option<Day>,
    /// The deadline the user removed from Today; equal to `deadline` while suppressed.
    pub deadline_suppressed: Option<Day>,
    /// Set on repeat templates (hidden): the rule in `repeat::to_text` form.
    pub repeat_rule: Option<String>,
    /// For instances: the template that created them.
    pub repeat_template: Option<i64>,
    /// Reminder time on the start date.
    pub reminder: Option<chrono::NaiveTime>,
    /// The day the reminder was last delivered.
    pub reminded_on: Option<Day>,
    /// Global id (sync); ties in every list are broken by it, so all devices show the same order.
    pub uid: String,
}

impl Task {
    pub fn is_template(&self) -> bool {
        self.repeat_rule.is_some()
    }
}

impl Task {
    /// An open Inbox task with zeroed bookkeeping; convenient for tests and fixtures.
    pub fn new_open(id: i64, title: &str) -> Task {
        Task {
            id,
            kind: Kind::Todo,
            title: title.to_string(),
            notes: String::new(),
            status: Status::Open,
            start: Start::Inbox,
            start_date: None,
            index: 0,
            today_index: 0,
            stop_time: None,
            trashed: false,
            created: 0,
            modified: 0,
            project: None,
            area: None,
            heading: None,
            deadline: None,
            deadline_suppressed: None,
            repeat_rule: None,
            repeat_template: None,
            reminder: None,
            reminded_on: None,
            uid: format!("{id:020}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_match_things() {
        assert_eq!(Status::Open.code(), 0);
        assert_eq!(Status::Canceled.code(), 2);
        assert_eq!(Status::Completed.code(), 3);
        assert_eq!(Status::from_code(3), Some(Status::Completed));
        assert_eq!(Status::from_code(1), None);
    }

    #[test]
    fn start_codes_match_things() {
        assert_eq!(Start::Inbox.code(), 0);
        assert_eq!(Start::Anytime.code(), 1);
        assert_eq!(Start::Later.code(), 2);
        assert_eq!(Start::from_code(2), Some(Start::Later));
        assert_eq!(Start::from_code(7), None);
    }

    #[test]
    fn list_numbers_are_1_to_7() {
        let numbers: Vec<u8> = ListId::ALL.iter().map(|l| l.number()).collect();
        assert_eq!(numbers, vec![1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(ListId::ALL[0], ListId::Inbox);
        assert_eq!(ListId::Today.title(), "Today");
        assert_eq!(ListId::Trash.number(), 7);
    }

    #[test]
    fn new_open_task_defaults_to_inbox() {
        let t = Task::new_open(5, "Buy milk");
        assert_eq!(t.id, 5);
        assert_eq!(t.title, "Buy milk");
        assert_eq!(t.status, Status::Open);
        assert_eq!(t.start, Start::Inbox);
        assert_eq!(t.start_date, None);
        assert!(!t.trashed);
    }
}
