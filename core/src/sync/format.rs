//! The files in the sync folder, as bytes before encryption: change files (a header line, then one
//! JSON line per change), checkpoints and device files (one JSON document each). Versioned: a file
//! from a newer omatodo is reported, never guessed at. Documented in `docs/sync-format.md`.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::clock::Stamp;

/// The format this build writes and the newest it reads.
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Area,
    Tag,
    /// A tag on a to-do; its uid is `"<task uid>:<tag uid>"`.
    Link,
    Checklist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Create,
    Update,
    Delete,
}

/// One change to one item: only the fields that changed (all of them for a create).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub stamp: Stamp,
    pub uid: String,
    pub kind: Kind,
    pub op: Op,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub fields: Map<String, Value>,
    /// For a notes change: the text the edit started from (to merge two edits).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_notes: Option<String>,
}

/// A batch of one device's changes; never edited after it is written.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeFile {
    pub version: u32,
    pub history: String,
    pub device: String,
    pub number: u64,
    pub changes: Vec<Change>,
}

/// A whole list as one device has it: every item's fields with their stamps, the deletions still
/// needed, the changes still waiting for an item they refer to, and how far it covers each
/// device's change files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub version: u32,
    pub history: String,
    pub device: String,
    pub covers: BTreeMap<String, u64>,
    pub items: BTreeMap<String, Item>,
    pub tombstones: BTreeMap<String, Stamp>,
    /// Changes read from the covered files that still wait for an item they refer to: covering a
    /// file means carrying everything in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    /// Field → (value, stamp of its last change).
    pub fields: BTreeMap<String, (Value, Stamp)>,
}

/// What a device says about itself: its name, when it was last active (its own wall clock), and how
/// far it has read every other device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceFile {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<String>,
    pub name: String,
    pub active_ms: i64,
    pub seen: BTreeMap<String, u64>,
}

/// The colors a computer shows, for other devices to use exactly: every installed theme's
/// `colors.toml` values as written (key to `#rrggbb`), and the one shown now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeFile {
    pub version: u32,
    pub current: Option<String>,
    pub palettes: BTreeMap<String, BTreeMap<String, String>>,
}

impl ThemeFile {
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a theme file always serializes")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<ThemeFile, FormatError> {
        versioned(utf8(bytes)?)
    }
}

/// Columns named differently in files: `(column, field, table a reference points into)`. A reference
/// holds the other item's uid; every other column keeps its name and its value.
const RENAMED: [(&str, &str, Option<&str>); 7] = [
    ("idx", "index", None),
    ("today_idx", "today_index", None),
    ("project_id", "project", Some("task")),
    ("area_id", "area", Some("area")),
    ("heading_id", "heading", Some("task")),
    ("repeat_template_id", "template", Some("task")),
    ("task_id", "task", Some("task")),
];

/// The field a table column is in files.
pub fn field_name(column: &str) -> &str {
    RENAMED.iter().find(|(c, _, _)| *c == column).map_or(column, |(_, f, _)| f)
}

/// The table column a field in a file is.
pub fn column_name(field: &str) -> &str {
    RENAMED.iter().find(|(_, f, _)| *f == field).map_or(field, |(c, _, _)| c)
}

/// The table a reference field points into (`None` for a plain value).
pub fn reference_table(field: &str) -> Option<&'static str> {
    RENAMED.iter().find(|(_, f, _)| *f == field).and_then(|(_, _, t)| *t)
}

/// A tag link's only field: whether the tag is on the to-do (links are never deleted for good, so
/// a tag can be removed and added again).
pub const PRESENT: &str = "present";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// Written by a newer omatodo: this one must not apply it.
    NewerVersion(u32),
    Invalid(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::NewerVersion(v) => write!(f, "written by a newer omatodo (format {v})"),
            FormatError::Invalid(why) => write!(f, "not a valid sync file: {why}"),
        }
    }
}

impl std::error::Error for FormatError {}

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    history: String,
    device: String,
    number: u64,
}

fn invalid(error: impl fmt::Display) -> FormatError {
    FormatError::Invalid(error.to_string())
}

#[derive(Deserialize)]
struct VersionOnly {
    version: u64,
}

/// Parses one JSON document, refusing a newer format before reading anything else.
fn versioned<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, FormatError> {
    let header: VersionOnly = serde_json::from_str(text).map_err(invalid)?;
    if header.version > u64::from(VERSION) {
        return Err(FormatError::NewerVersion(u32::try_from(header.version).unwrap_or(u32::MAX)));
    }
    serde_json::from_str(text).map_err(invalid)
}

fn utf8(bytes: &[u8]) -> Result<&str, FormatError> {
    std::str::from_utf8(bytes).map_err(invalid)
}

impl ChangeFile {
    pub fn to_bytes(&self) -> Vec<u8> {
        let header = Header { version: self.version, history: self.history.clone(), device: self.device.clone(), number: self.number };
        let mut text = serde_json::to_string(&header).expect("a header always serializes");
        for change in &self.changes {
            text.push('\n');
            text.push_str(&serde_json::to_string(change).expect("a change always serializes"));
        }
        text.push('\n');
        text.into_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<ChangeFile, FormatError> {
        let mut lines = utf8(bytes)?.lines().filter(|line| !line.trim().is_empty());
        let header: Header = versioned(lines.next().ok_or_else(|| invalid("empty file"))?)?;
        let changes = lines.map(|line| serde_json::from_str(line).map_err(invalid)).collect::<Result<_, _>>()?;
        Ok(ChangeFile { version: header.version, history: header.history, device: header.device, number: header.number, changes })
    }
}

impl Checkpoint {
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a checkpoint always serializes")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Checkpoint, FormatError> {
        versioned(utf8(bytes)?)
    }
}

impl DeviceFile {
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a device file always serializes")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<DeviceFile, FormatError> {
        versioned(utf8(bytes)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn theme_file_round_trips() {
        let palette = BTreeMap::from([("background".to_string(), "#1a1b26".to_string()), ("accent".to_string(), "#7aa2f7".to_string())]);
        let theme = ThemeFile { version: VERSION, current: Some("tokyo-night".into()), palettes: BTreeMap::from([("tokyo-night".to_string(), palette)]) };
        assert_eq!(ThemeFile::from_bytes(&theme.to_bytes()), Ok(theme.clone()));
        let newer = ThemeFile { version: VERSION + 1, ..theme };
        assert_eq!(ThemeFile::from_bytes(&newer.to_bytes()), Err(FormatError::NewerVersion(VERSION + 1)));
    }

    fn stamp(ms: i64) -> Stamp {
        Stamp { ms, counter: 0, device: "Laptop".into(), derived: false }
    }

    fn change() -> Change {
        let mut fields = Map::new();
        fields.insert("title".into(), json!("Call mom"));
        fields.insert("project".into(), Value::Null);
        Change { stamp: stamp(5), uid: "Abc".into(), kind: Kind::Task, op: Op::Create, fields, base_notes: None }
    }

    #[test]
    fn change_files_round_trip() {
        let mut notes = change();
        notes.op = Op::Update;
        notes.fields = Map::from_iter([("notes".to_string(), json!("two\nlines 🙂"))]);
        notes.base_notes = Some("one".into());
        let file = ChangeFile { version: VERSION, history: "H1".into(), device: "Laptop".into(), number: 124, changes: vec![change(), notes] };
        let bytes = file.to_bytes();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert_eq!(text.lines().count(), 3, "a header line, then one line per change: {text}");
        assert_eq!(ChangeFile::from_bytes(&bytes), Ok(file));
    }

    #[test]
    fn checkpoint_round_trips() {
        let item = Item { kind: Kind::Task, fields: BTreeMap::from([("title".to_string(), (json!("Call mom"), stamp(5)))]) };
        let checkpoint = Checkpoint {
            version: VERSION,
            history: "H1".into(),
            device: "Laptop".into(),
            covers: BTreeMap::from([("Phone".to_string(), 7)]),
            items: BTreeMap::from([("Abc".to_string(), item)]),
            tombstones: BTreeMap::from([("Gone".to_string(), stamp(9))]),
            pending: Vec::new(),
        };
        assert_eq!(Checkpoint::from_bytes(&checkpoint.to_bytes()), Ok(checkpoint));
        let device = DeviceFile {
            version: VERSION,
            device: Some("Laptop".into()),
            history: Some("H1".into()),
            name: "laptop".into(),
            active_ms: 42,
            seen: BTreeMap::from([("Phone".to_string(), 7)]),
        };
        assert_eq!(DeviceFile::from_bytes(&device.to_bytes()), Ok(device));
    }

    #[test]
    fn fields_have_file_names() {
        assert_eq!(field_name("project_id"), "project");
        assert_eq!(column_name("project"), "project_id");
        assert_eq!(field_name("title"), "title");
        assert_eq!((field_name("idx"), column_name("today_index")), ("index", "today_idx"));
        assert_eq!(reference_table("heading"), Some("task"));
        assert_eq!(reference_table("area"), Some("area"));
        assert_eq!(reference_table("title"), None);
    }

    #[test]
    fn newer_version_is_reported() {
        let file = ChangeFile { version: VERSION + 1, history: "H1".into(), device: "Laptop".into(), number: 1, changes: vec![change()] };
        assert_eq!(ChangeFile::from_bytes(&file.to_bytes()), Err(FormatError::NewerVersion(VERSION + 1)));
        let device = DeviceFile { version: VERSION + 1, device: None, history: None, name: "x".into(), active_ms: 0, seen: BTreeMap::new() };
        assert_eq!(DeviceFile::from_bytes(&device.to_bytes()), Err(FormatError::NewerVersion(VERSION + 1)));
        assert!(matches!(ChangeFile::from_bytes(b"{\"version\":1"), Err(FormatError::Invalid(_))));
    }
}
