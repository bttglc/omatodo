//! Areas: long-lived spheres of responsibility that group projects and loose to-dos.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    pub id: i64,
    pub title: String,
    pub index: i64,
    /// Global id (sync).
    pub uid: String,
}
