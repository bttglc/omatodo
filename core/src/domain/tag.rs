//! Tags and checklist items attached to tasks.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub id: i64,
    pub title: String,
    pub index: i64,
    /// Global id (sync): the tag's name.
    pub uid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistItem {
    pub id: i64,
    pub task_id: i64,
    pub title: String,
    pub done: bool,
    pub index: i64,
    /// Global id (sync).
    pub uid: String,
}
