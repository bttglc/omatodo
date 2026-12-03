//! SQLite persistence. Holds data only; which list a task belongs to is decided by `domain::rules`.

mod schema;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::domain::area::Area;
use chrono::{NaiveDateTime, NaiveTime};

use crate::domain::day::{self, Day};
use crate::domain::repeat::{self, RepeatMode, Rule};
use crate::domain::tag::{ChecklistItem, Tag};
use crate::domain::task::{Kind, Start, Status, Task};
use crate::domain::when::{promotion_order, Placement};
use crate::sync::capture::{self, ITEM_TABLES, LINK};
use crate::sync::ids;

pub struct Store {
    conn: Connection,
    flags: Arc<SyncFlags>,
}

/// What the change-recording triggers ask about the writes being made right now.
#[derive(Debug, Default)]
struct SyncFlags {
    /// Other devices' changes are being applied: they are not recorded again.
    applying: AtomicBool,
    /// omatodo is making automatic changes (promotion into Today, repeat copies).
    derived: AtomicBool,
}

/// A change waiting to be sent: an item created, deleted, or one field of it updated. `uid` is
/// `None` when the row is gone again (nothing to send).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxRow {
    pub seq: i64,
    pub entity: String,
    pub uid: Option<String>,
    pub field: Option<String>,
    pub op: String,
    /// Where the notes started, for a notes change.
    pub old: Option<String>,
    pub derived: bool,
}

/// Tables whose rows have a global `uid`.
const UID_TABLES: [&str; 4] = ["task", "area", "tag", "checklist_item"];

/// Every user table's rows at one moment; `Store::restore` puts them back (undo/redo).
#[derive(Debug, Clone)]
pub struct Snapshot {
    tables: Vec<(&'static str, Vec<Vec<rusqlite::types::Value>>)>,
}

/// What undoing one step needs: the rows the step changed or removed, as they were, and the keys
/// of the rows it added. Small where a snapshot holds every row (undo keeps many of these).
#[derive(Debug, Clone, Default)]
pub struct Delta {
    tables: Vec<TableStep>,
}

/// A row's identity in its table: its id (a setting's key), or both ids for a tag on a to-do.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum RowKey {
    Int(i64),
    Text(String),
    Pair(i64, i64),
    Other(String),
}

/// One table's part of a step back: `(table, rows to put back, keys of rows to take out)`.
type TableStep = (&'static str, Vec<Vec<rusqlite::types::Value>>, Vec<RowKey>);

impl Delta {
    /// How many rows it holds or takes out.
    pub fn rows(&self) -> usize {
        self.tables.iter().map(|(_, put, out)| put.len() + out.len()).sum()
    }
}

fn row_key(table: &str, row: &[rusqlite::types::Value]) -> RowKey {
    use rusqlite::types::Value;
    if table == "task_tag" {
        if let [Value::Integer(a), Value::Integer(b), ..] = row {
            return RowKey::Pair(*a, *b);
        }
        let n = 2.min(row.len());
        return RowKey::Other(format!("{:?}", &row[..n]));
    }
    match row.first() {
        Some(Value::Integer(id)) => RowKey::Int(*id),
        Some(Value::Text(s)) => RowKey::Text(s.clone()),
        _ => RowKey::Other(format!("{:?}", &row[..1.min(row.len())])),
    }
}

impl Snapshot {
    /// The step back from `after` to this snapshot.
    pub fn delta_to(&self, after: &Snapshot) -> Delta {
        let mut tables = Vec::new();
        for (table, rows) in &self.tables {
            let later: HashMap<RowKey, &Vec<rusqlite::types::Value>> = after
                .tables
                .iter()
                .find(|(t, _)| t == table)
                .map(|(_, rows)| rows.iter().map(|r| (row_key(table, r), r)).collect())
                .unwrap_or_default();
            let earlier: HashSet<RowKey> = rows.iter().map(|r| row_key(table, r)).collect();
            let put: Vec<_> = rows.iter().filter(|r| later.get(&row_key(table, r)) != Some(r)).cloned().collect();
            let out: Vec<RowKey> = later.keys().filter(|k| !earlier.contains(*k)).cloned().collect();
            if !put.is_empty() || !out.is_empty() {
                tables.push((*table, put, out));
            }
        }
        Delta { tables }
    }

    /// This snapshot with a step taken back (`delta` from `delta_to`).
    pub fn with(&self, delta: &Delta) -> Snapshot {
        let mut tables = self.tables.clone();
        for (table, put, out) in &delta.tables {
            let Some((_, rows)) = tables.iter_mut().find(|(t, _)| t == table) else { continue };
            let gone: HashSet<RowKey> = out.iter().cloned().chain(put.iter().map(|r| row_key(table, r))).collect();
            rows.retain(|r| !gone.contains(&row_key(table, r)));
            rows.extend(put.iter().cloned());
        }
        Snapshot { tables }
    }

    /// Every table's rows in key order (to compare two snapshots).
    pub fn sorted(&self) -> Vec<(&'static str, Vec<String>)> {
        self.tables
            .iter()
            .map(|(table, rows)| {
                let mut keyed: Vec<String> = rows.iter().map(|r| format!("{r:?}")).collect();
                keyed.sort();
                (*table, keyed)
            })
            .collect()
    }
}

/// The `setting` key recording the day the deadline notice went out (kept across undo).
pub const NOTICE_SENT_KEY: &str = "deadline_notified_on";

/// Tables a snapshot covers (everything the user can change).
const SNAPSHOT_TABLES: [&str; 6] = ["task", "area", "tag", "task_tag", "checklist_item", "setting"];

/// What a column holds, for values that come from outside (other devices' files, an import).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Whole,
    WholeOrNone,
    Text,
    TextOrNone,
    /// `YYYY-MM-DD`, or none.
    Day,
    /// `HH:MM`, or none.
    Time,
}

fn shape(table: &str, column: &str) -> Option<Shape> {
    use Shape::*;
    Some(match (table, column) {
        (_, "id") => Whole,
        (_, "uid") => TextOrNone,
        ("task", "title" | "notes") => Text,
        ("task", "status" | "start" | "evening" | "idx" | "today_idx" | "trashed" | "created" | "modified" | "kind") => Whole,
        ("task", "stop_time" | "project_id" | "area_id" | "heading_id" | "repeat_template_id") => WholeOrNone,
        ("task", "start_date" | "deadline" | "deadline_suppressed" | "reminded_on") => Day,
        ("task", "repeat_rule") => TextOrNone,
        ("task", "reminder") => Time,
        ("area" | "tag", "title") => Text,
        ("area" | "tag", "idx") => Whole,
        ("task_tag", "task_id" | "tag_id") => Whole,
        ("checklist_item", "task_id" | "done" | "idx") => Whole,
        ("checklist_item", "title") => Text,
        ("setting", "key" | "value") => Text,
        _ => return None,
    })
}

/// Whether `value` is what `table.column` holds: a value of the wrong kind would make the list
/// unreadable, so values from other devices and imports are checked before they are written.
pub(crate) fn value_fits(table: &str, column: &str, value: &serde_json::Value) -> bool {
    use serde_json::Value;
    let whole = |v: &Value| v.is_i64() || v.is_boolean();
    let text = |v: &Value, ok: &dyn Fn(&str) -> bool| v.as_str().is_some_and(ok);
    if column == "uid" {
        return value.is_null() || text(value, &|s| !s.is_empty() && !s.contains(':'));
    }
    match shape(table, column) {
        None => false,
        Some(Shape::Whole) => whole(value),
        Some(Shape::WholeOrNone) => value.is_null() || whole(value),
        Some(Shape::Text) => value.is_string(),
        Some(Shape::TextOrNone) => value.is_null() || value.is_string(),
        Some(Shape::Day) => value.is_null() || text(value, &|t| day::from_text(t).is_some()),
        Some(Shape::Time) => value.is_null() || text(value, &|t| chrono::NaiveTime::parse_from_str(t, "%H:%M").is_ok()),
    }
}

/// Fields chosen when a task is created; everything else starts empty/open.
#[derive(Debug, Clone, Default)]
pub struct NewTask {
    pub kind: Kind,
    pub project: Option<i64>,
    pub area: Option<i64>,
    pub heading: Option<i64>,
    pub title: String,
    pub start: Start,
    pub start_date: Option<Day>,
    pub index: i64,
    pub today_index: i64,
    pub now: i64,
}

/// Where `move_task` puts a task. `NoArea` takes a project out of its area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Inbox,
    Area(i64),
    Project(i64),
    Heading(i64),
    NoArea,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderField {
    Index,
    TodayIndex,
}

/// Gap left between consecutive manual positions.
pub const INDEX_STEP: i64 = 10;

/// What a person can do about a database error, in plain words: a file that can't be read (the
/// daily backups are next to it) or one that can't be written. `None` for anything else.
pub fn explain(error: &anyhow::Error, path: &Path) -> Option<String> {
    let code = error.chain().find_map(|cause| match cause.downcast_ref::<rusqlite::Error>() {
        Some(rusqlite::Error::SqliteFailure(failure, _)) => Some(failure.code),
        _ => None,
    })?;
    let backups = path.parent().unwrap_or(Path::new(".")).join("backups");
    match code {
        rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt => Some(format!(
            "{} can't be read: it is damaged or isn't omatodo's. The daily backups are in {}; with omatodo closed, copy the newest over it.",
            path.display(),
            backups.display()
        )),
        rusqlite::ErrorCode::ReadOnly | rusqlite::ErrorCode::CannotOpen | rusqlite::ErrorCode::PermissionDenied => Some(format!(
            "omatodo can't write to {}: check that the file and its folder are yours and not read-only.",
            path.display()
        )),
        _ => None,
    }
}

/// Empties references to rows that no longer exist, as sync does for a deleted item: a to-do keeps
/// its place without the project, area, heading or repeat; tags on a missing to-do or of a missing
/// tag, and checklist items of a missing to-do, go.
fn drop_dangling_references(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE task SET project_id = NULL WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM task);
         UPDATE task SET area_id = NULL WHERE area_id IS NOT NULL AND area_id NOT IN (SELECT id FROM area);
         UPDATE task SET heading_id = NULL WHERE heading_id IS NOT NULL AND heading_id NOT IN (SELECT id FROM task);
         UPDATE task SET repeat_template_id = NULL
             WHERE repeat_template_id IS NOT NULL AND repeat_template_id NOT IN (SELECT id FROM task);
         DELETE FROM task_tag WHERE task_id NOT IN (SELECT id FROM task) OR tag_id NOT IN (SELECT id FROM tag);
         DELETE FROM checklist_item WHERE task_id NOT IN (SELECT id FROM task);",
    )?;
    Ok(())
}

/// Largest `idx` we add `INDEX_STEP` to without risking SQLite promoting the result to REAL.
const MAX_INDEX_BASE: i64 = i64::MAX - INDEX_STEP;

/// Restricts a newly created database file to the owner on Unix (`0o600`).
#[cfg(unix)]
fn precreate_private(path: &Path) {
    use std::os::unix::fs::OpenOptionsExt;
    if !path.exists() {
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
    }
}

#[cfg(not(unix))]
fn precreate_private(_path: &Path) {}

#[cfg(unix)]
pub(crate) fn set_private_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
pub(crate) fn set_private_file(_path: &Path) {}

#[cfg(unix)]
pub(crate) fn set_private_dir(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
pub(crate) fn set_private_dir(_path: &Path) {}

/// Restores an atomic flag even if the closure panics.
struct FlagGuard<'a> {
    flag: &'a AtomicBool,
    before: bool,
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(self.before, Ordering::SeqCst);
    }
}

/// Re-entrant transaction/savepoint guard that rolls back on drop unless committed.
struct ScopeTx<'a> {
    conn: &'a Connection,
    savepoint: Option<String>,
    committed: bool,
}

impl<'a> ScopeTx<'a> {
    fn begin_write(conn: &'a Connection) -> rusqlite::Result<Self> {
        if conn.is_autocommit() {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            Ok(Self { conn, savepoint: None, committed: false })
        } else {
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let name = format!("sp_{}", COUNTER.fetch_add(1, Ordering::Relaxed));
            conn.execute_batch(&format!("SAVEPOINT {name}"))?;
            Ok(Self { conn, savepoint: Some(name), committed: false })
        }
    }

    fn begin_read(conn: &'a Connection) -> rusqlite::Result<Option<Self>> {
        if conn.is_autocommit() {
            conn.execute_batch("BEGIN DEFERRED")?;
            Ok(Some(Self { conn, savepoint: None, committed: false }))
        } else {
            Ok(None)
        }
    }

    fn commit(mut self) -> rusqlite::Result<()> {
        match &self.savepoint {
            None => self.conn.execute_batch("COMMIT")?,
            Some(name) => self.conn.execute_batch(&format!("RELEASE SAVEPOINT {name}"))?,
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for ScopeTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            match &self.savepoint {
                None => {
                    let _ = self.conn.execute_batch("ROLLBACK");
                }
                Some(name) => {
                    let _ = self.conn.execute_batch(&format!("ROLLBACK TO SAVEPOINT {name}; RELEASE SAVEPOINT {name}"));
                }
            }
        }
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        precreate_private(path);
        let conn = Connection::open(path).with_context(|| format!("cannot open database {}", path.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let mode: String = conn.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap_or_default();
        if !mode.eq_ignore_ascii_case("wal") {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        let _ = conn.pragma_update(None, "temp_store", "MEMORY");
        Store::init(conn)
    }

    pub fn in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    /// SQLite's own check of the file plus every reference between rows: "ok", or what is wrong.
    pub fn integrity_check(&self) -> Result<String> {
        let mut problems: Vec<String> = Vec::new();
        let mut check = self.conn.prepare("PRAGMA integrity_check")?;
        for row in check.query_map([], |r| r.get::<_, String>(0))? {
            let row = row?;
            if row != "ok" {
                problems.push(row);
            }
        }
        // The rows' references to each other (kept by omatodo, not declared to SQLite).
        const REFERENCES: &[(&str, &str)] = &[
            ("checklist_item points at a missing to-do", "SELECT count(*) FROM checklist_item WHERE task_id NOT IN (SELECT id FROM task)"),
            ("task_tag points at a missing to-do", "SELECT count(*) FROM task_tag WHERE task_id NOT IN (SELECT id FROM task)"),
            ("task_tag points at a missing tag", "SELECT count(*) FROM task_tag WHERE tag_id NOT IN (SELECT id FROM tag)"),
            ("task points at a missing project", "SELECT count(*) FROM task WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM task)"),
            ("task points at a missing area", "SELECT count(*) FROM task WHERE area_id IS NOT NULL AND area_id NOT IN (SELECT id FROM area)"),
            ("task points at a missing heading", "SELECT count(*) FROM task WHERE heading_id IS NOT NULL AND heading_id NOT IN (SELECT id FROM task)"),
            ("task points at a missing repeat template", "SELECT count(*) FROM task WHERE repeat_template_id IS NOT NULL AND repeat_template_id NOT IN (SELECT id FROM task)"),
        ];
        for (what, query) in REFERENCES {
            let n: i64 = self.conn.query_row(query, [], |r| r.get(0))?;
            if n > 0 {
                problems.push(format!("{n} {what}"));
            }
        }
        Ok(if problems.is_empty() { "ok".to_string() } else { problems.join("; ") })
    }

    fn init(mut conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let _ = conn.pragma_update(None, "secure_delete", "ON");
        schema::migrate(&mut conn)?;
        let flags = Arc::new(SyncFlags::default());
        for (name, which) in [(capture::APPLYING_FN, 0), (capture::DERIVED_FN, 1)] {
            let flags = flags.clone();
            conn.create_scalar_function(name, 0, FunctionFlags::SQLITE_UTF8, move |_| {
                let flag = if which == 0 { &flags.applying } else { &flags.derived };
                Ok(i64::from(flag.load(Ordering::SeqCst)))
            })?;
        }
        let store = Store { conn, flags };
        store.prepare_sync()?;
        Ok(store)
    }

    /// Every row gets a global id (rows just migrated or imported have none yet), and this
    /// connection records changes while sync is on.
    fn prepare_sync(&self) -> Result<()> {
        let missing: i64 = self.conn.query_row(
            "SELECT (SELECT count(*) FROM task WHERE uid IS NULL) + (SELECT count(*) FROM area WHERE uid IS NULL)
                  + (SELECT count(*) FROM tag WHERE uid IS NULL) + (SELECT count(*) FROM checklist_item WHERE uid IS NULL)",
            [],
            |row| row.get(0),
        )?;
        if missing > 0 {
            self.fill_missing_uids()?;
        }
        let uid_indexes: i64 = self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name IN ('task_uid', 'area_uid', 'tag_uid', 'checklist_item_uid')",
            [],
            |row| row.get(0),
        )?;
        if uid_indexes < 4 {
            self.conn.execute_batch(
                "CREATE UNIQUE INDEX IF NOT EXISTS task_uid ON task(uid);
                 CREATE UNIQUE INDEX IF NOT EXISTS area_uid ON area(uid);
                 CREATE UNIQUE INDEX IF NOT EXISTS tag_uid ON tag(uid);
                 CREATE UNIQUE INDEX IF NOT EXISTS checklist_item_uid ON checklist_item(uid);",
            )?;
        }
        self.conn.execute_batch(capture::session_sql())?;
        Ok(())
    }

    fn fill_missing_uids(&self) -> Result<()> {
        let tx = self.write_tx()?;
        fill_missing_uids_on(&tx)?;
        tx.commit()?;
        Ok(())
    }

    // ----- sync -----

    /// The connection, for the sync module's own queries.
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Runs `f` inside a write transaction (or a nested savepoint if already inside one).
    pub fn in_write_tx<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let guard = ScopeTx::begin_write(&self.conn)?;
        let out = f()?;
        guard.commit()?;
        Ok(out)
    }

    /// Runs `f` inside a consistent read transaction when not already in a transaction.
    pub fn in_read_tx<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let guard = ScopeTx::begin_read(&self.conn)?;
        let out = f()?;
        if let Some(g) = guard {
            g.commit()?;
        }
        Ok(out)
    }

    /// A transaction that changes the database: it takes the write lock first (IMMEDIATE), so
    /// another process (the reminder timer, `omatodo add`) writing at the same moment makes it wait
    /// rather than fail.
    pub fn write_tx(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)
    }

    pub fn sync_state(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM sync_state WHERE key = ?1", [key], |row| row.get(0)).optional()?)
    }

    pub fn set_sync_state(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_state (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    fn capturing(&self) -> Result<bool> {
        Ok(self.sync_state("capture")?.as_deref() == Some("1"))
    }

    pub fn uid_of(&self, table: &str, id: i64) -> Result<Option<String>> {
        anyhow::ensure!(UID_TABLES.contains(&table), "no ids in {table}");
        Ok(self.conn.query_row(&format!("SELECT uid FROM {table} WHERE id = ?1"), [id], |row| row.get(0)).optional()?.flatten())
    }

    pub fn id_of(&self, table: &str, uid: &str) -> Result<Option<i64>> {
        anyhow::ensure!(UID_TABLES.contains(&table), "no ids in {table}");
        Ok(self.conn.query_row(&format!("SELECT id FROM {table} WHERE uid = ?1"), [uid], |row| row.get(0)).optional()?)
    }

    /// The changes waiting to be sent, oldest first.
    pub fn outbox(&self) -> Result<Vec<OutboxRow>> {
        // Rows recorded on insert carry the row's local id; its uid is looked up now.
        let rows: Vec<(OutboxRow, Option<i64>)> = self
            .conn
            .prepare("SELECT seq, entity, uid, field, op, old, derived, row_id FROM outbox ORDER BY seq")?
            .query_map([], |r| {
                let row = OutboxRow {
                    seq: r.get(0)?,
                    entity: r.get(1)?,
                    uid: r.get(2)?,
                    field: r.get(3)?,
                    op: r.get(4)?,
                    old: r.get(5)?,
                    derived: r.get(6)?,
                };
                Ok((row, r.get(7)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(mut row, row_id)| {
                if let (None, Some(id)) = (&row.uid, row_id) {
                    row.uid = self.uid_for_row(&row.entity, id)?;
                }
                Ok(row)
            })
            .collect()
    }

    fn uid_for_row(&self, entity: &str, row: i64) -> Result<Option<String>> {
        let sql = match entity {
            LINK => "SELECT t.uid || ':' || g.uid FROM task_tag l JOIN task t ON t.id = l.task_id JOIN tag g ON g.id = l.tag_id WHERE l.rowid = ?1",
            "task" => "SELECT uid FROM task WHERE id = ?1",
            "area" => "SELECT uid FROM area WHERE id = ?1",
            "tag" => "SELECT uid FROM tag WHERE id = ?1",
            "checklist" => "SELECT uid FROM checklist_item WHERE id = ?1",
            other => anyhow::bail!("unknown outbox entity {other}"),
        };
        Ok(self.conn.query_row(sql, [row], |r| r.get(0)).optional()?.flatten())
    }

    /// Whether changes are waiting to be sent.
    pub fn has_outbox(&self) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM outbox)", [], |r| r.get(0))?)
    }

    /// Forgets the outbox up to and including `seq` (they have been written out).
    pub fn clear_outbox(&self, seq: i64) -> Result<()> {
        self.conn.execute("DELETE FROM outbox WHERE seq <= ?1", [seq])?;
        Ok(())
    }

    /// Runs `f` without recording its changes (other devices' changes being applied).
    pub fn without_capture<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let before = self.flags.applying.swap(true, Ordering::SeqCst);
        let _guard = FlagGuard { flag: &self.flags.applying, before };
        f()
    }

    /// Runs `f`, recording its changes as automatic consequences (they never beat a person's edit).
    fn derived<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let before = self.flags.derived.swap(true, Ordering::SeqCst);
        let _guard = FlagGuard { flag: &self.flags.derived, before };
        f()
    }

    /// Rows changed through this connection since it opened; compare before/after an action to see
    /// whether it wrote anything.
    pub fn total_changes(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT total_changes()", [], |row| row.get(0))?)
    }

    /// Changes whenever another connection (the quick-entry window, `omatodo add`, the reminder
    /// timer) commits a change; this connection's own writes leave it alone.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.conn.pragma_query_value(None, "data_version", |row| row.get(0))?)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.in_read_tx(|| snapshot_on(&self.conn))
    }

    /// Replaces all user data with a snapshot (ids are not reused afterwards). Which reminders were
    /// already sent is kept: a notification can't be taken back, so undo must not send it again.
    pub fn restore(&self, snapshot: &Snapshot) -> Result<()> {
        self.without_capture(|| self.restore_rows(snapshot))
    }

    fn restore_rows(&self, snapshot: &Snapshot) -> Result<()> {
        let tx = self.write_tx()?;
        // Take the pre-restore snapshot inside the write transaction to avoid TOCTOU races.
        let before = if self.capturing()? { Some(snapshot_on(&tx)?) } else { None };
        let sent: Vec<(i64, String)> = tx
            .prepare("SELECT id, reminded_on FROM task WHERE reminded_on IS NOT NULL")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let notice_sent: Option<String> = tx
            .query_row("SELECT value FROM setting WHERE key = ?1", [NOTICE_SENT_KEY], |row| row.get(0))
            .optional()?;
        for (table, rows) in &snapshot.tables {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
            let Some(first) = rows.first() else { continue };
            let placeholders = vec!["?"; first.len()].join(", ");
            let mut insert = tx.prepare(&format!("INSERT INTO {table} VALUES ({placeholders})"))?;
            for row in rows {
                insert.execute(rusqlite::params_from_iter(row.iter()))?;
            }
        }
        // A row made after the step (a repeat's copy, another device's change) may point at a row
        // the step brings back to before it existed.
        drop_dangling_references(&tx)?;
        for (id, day) in sent {
            tx.execute("UPDATE task SET reminded_on = ?2 WHERE id = ?1", params![id, day])?;
        }
        if let Some(day) = notice_sent {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![NOTICE_SENT_KEY, day],
            )?;
        }
        if let Some(before) = &before {
            // Tags are names, never deleted by sync: undoing a new tag keeps it, unused.
            if let Some((_, tags)) = before.tables.iter().find(|(t, _)| *t == "tag")
                && let Some(first) = tags.first()
            {
                let placeholders = vec!["?"; first.len()].join(", ");
                let mut insert = tx.prepare(&format!("INSERT OR IGNORE INTO tag VALUES ({placeholders})"))?;
                for row in tags {
                    insert.execute(rusqlite::params_from_iter(row.iter()))?;
                }
            }
            record_differences(&tx, before, &snapshot_on(&tx)?)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Whether a country's holidays for `year` were fetched (even if there were none).
    pub fn has_holiday_year(&self, country: &str, year: i32) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM holiday_year WHERE country = ?1 AND year = ?2)",
            params![country, year],
            |row| row.get(0),
        )?)
    }

    /// Replaces a country's holidays for `year` with a fresh fetch.
    pub fn set_holidays(&self, country: &str, year: i32, days: &[(Day, String)]) -> Result<()> {
        let tx = self.write_tx()?;
        tx.execute(
            "DELETE FROM holiday WHERE country = ?1 AND day >= ?2 AND day <= ?3",
            params![country, format!("{year:04}-01-01"), format!("{year:04}-12-31")],
        )?;
        for (day, name) in days.iter().filter(|(d, _)| chrono::Datelike::year(d) == year) {
            tx.execute("INSERT OR IGNORE INTO holiday (country, day, name) VALUES (?1, ?2, ?3)", params![country, day::to_text(*day), name])?;
        }
        tx.execute("INSERT OR IGNORE INTO holiday_year (country, year) VALUES (?1, ?2)", params![country, year])?;
        tx.commit()?;
        Ok(())
    }

    /// A country's holidays from `from` to `to` (inclusive), in date order.
    pub fn holidays_between(&self, country: &str, from: Day, to: Day) -> Result<Vec<(Day, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT day, name FROM holiday WHERE country = ?1 AND day >= ?2 AND day <= ?3 ORDER BY day, name")?;
        let rows = stmt
            .query_map(params![country, day::to_text(from), day::to_text(to)], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter_map(|(d, name)| day::from_text(&d).map(|d| (d, name))).collect())
    }

    /// Every user table (the ones undo covers) as rows of `{column: value}`, for export.
    pub fn tables_json(&self) -> Result<serde_json::Map<String, serde_json::Value>> {
        use rusqlite::types::ValueRef;
        use serde_json::Value;
        self.in_read_tx(|| {
            let mut tables = serde_json::Map::new();
            for table in SNAPSHOT_TABLES {
                let mut stmt = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
                let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
                let rows = stmt
                    .query_map([], |row| {
                        let mut object = serde_json::Map::new();
                        for (i, name) in names.iter().enumerate() {
                            let value = match row.get_ref(i)? {
                                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                                ValueRef::Integer(n) => Value::from(n),
                                ValueRef::Real(x) => Value::from(x),
                                ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
                            };
                            object.insert(name.clone(), value);
                        }
                        Ok(Value::Object(object))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                tables.insert(table.to_string(), Value::Array(rows));
            }
            Ok(tables)
        })
    }

    /// Whether the database holds no to-dos, areas, tags, links, checklist items or settings yet.
    pub fn is_empty(&self) -> Result<bool> {
        is_empty_on(&self.conn)
    }

    /// Inserts exported rows in one transaction; columns this schema doesn't have are skipped.
    /// Rejects non-empty databases inside the same write transaction to prevent races.
    pub fn insert_tables_json(&self, tables: &serde_json::Map<String, serde_json::Value>) -> Result<()> {
        use rusqlite::types::Value as Sql;
        use serde_json::Value;
        self.in_write_tx(|| {
            if !is_empty_on(&self.conn)? {
                anyhow::bail!("import only goes into an empty database; use --db with a new file");
            }
            for table in SNAPSHOT_TABLES {
                let Some(rows) = tables.get(table).and_then(Value::as_array) else { continue };
                let known: Vec<String> = self
                    .conn
                    .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for row in rows {
                    let object = row.as_object().with_context(|| format!("a {table} row is not an object"))?;
                    let mut columns = Vec::new();
                    let mut values = Vec::new();
                    for (name, value) in object.iter().filter(|(name, _)| known.contains(name)) {
                        anyhow::ensure!(
                            value_fits(table, name, value),
                            "this export's {table}.{name} holds {value}, which omatodo can't keep there"
                        );
                        let sql = match value {
                            Value::Null => Sql::Null,
                            Value::Bool(b) => Sql::Integer(i64::from(*b)),
                            Value::Number(n) => match n.as_i64() {
                                Some(i) => Sql::Integer(i),
                                None => Sql::Real(n.as_f64().unwrap_or_default()),
                            },
                            Value::String(s) => Sql::Text(s.clone()),
                            _ => anyhow::bail!("unexpected value in {table}.{name}"),
                        };
                        columns.push(name.as_str());
                        values.push(sql);
                    }
                    anyhow::ensure!(!columns.is_empty(), "a {table} row has no recognized columns");
                    let placeholders = vec!["?"; columns.len()].join(", ");
                    self.conn.execute(
                        &format!("INSERT INTO {table} ({}) VALUES ({placeholders})", columns.join(", ")),
                        rusqlite::params_from_iter(values),
                    )?;
                }
            }
            // A hand-edited or damaged export may point at rows it doesn't have.
            drop_dangling_references(&self.conn)?;
            // Pre-v7 exports carry no `uid` columns (notably tags, which have no insert trigger).
            fill_missing_uids_on(&self.conn)?;
            Ok(())
        })
    }

    /// Writes a consistent copy of the whole database to `path` (which must not exist).
    pub fn vacuum_into(&self, path: &Path) -> Result<()> {
        let path_str = path.to_str().with_context(|| format!("backup path is not valid UTF-8: {}", path.display()))?;
        self.conn.execute("VACUUM INTO ?1", [path_str])?;
        set_private_file(path);
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        schema::version(&self.conn)
    }

    pub fn all_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, notes, status, start, start_date, idx, today_idx,
                    stop_time, trashed, created, modified, kind, project_id, area_id, heading_id,
                    deadline, deadline_suppressed, repeat_rule, repeat_template_id, reminder, reminded_on, uid
             FROM task ORDER BY id",
        )?;
        let tasks = stmt.query_map([], task_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(tasks)
    }

    pub fn insert(&self, new: NewTask) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO task (title, start, start_date, idx, today_idx, created, modified,
                               kind, project_id, area_id, heading_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10)",
            params![
                new.title,
                new.start.code(),
                new.start_date.map(day::to_text),
                new.index,
                new.today_index,
                new.now,
                new.kind.code(),
                new.project,
                new.area,
                new.heading
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_title(&self, id: i64, title: &str, now: i64) -> Result<()> {
        self.exec("UPDATE task SET title = ?2, modified = ?3 WHERE id = ?1", params![id, title, now])
    }

    pub fn update_notes(&self, id: i64, notes: &str, now: i64) -> Result<()> {
        self.exec("UPDATE task SET notes = ?2, modified = ?3 WHERE id = ?1", params![id, notes, now])
    }

    /// Reopening clears the stop time; completing or canceling stamps it with `now`.
    pub fn set_status(&self, id: i64, status: Status, now: i64) -> Result<()> {
        let stop = (status != Status::Open).then_some(now);
        self.exec(
            "UPDATE task SET status = ?2, stop_time = ?3, modified = ?4 WHERE id = ?1",
            params![id, status.code(), stop, now],
        )
    }

    /// Sets When. A reminder rings on the start date, so it goes when the date does.
    pub fn apply_placement(&self, id: i64, placement: &Placement, now: i64) -> Result<()> {
        self.in_write_tx(|| {
            self.conn.execute(
                "UPDATE task SET start = ?2, start_date = ?3, modified = ?4,
                                 reminder = CASE WHEN ?3 IS NULL THEN NULL ELSE reminder END
                 WHERE id = ?1",
                params![id, placement.start.code(), placement.start_date.map(day::to_text), now],
            )?;
            if placement.to_today_top {
                let top = self.today_top(&self.conn)?;
                self.conn.execute("UPDATE task SET today_idx = ?2 WHERE id = ?1", params![id, top.saturating_sub(1)])?;
            }
            Ok(())
        })
    }

    pub fn set_trashed(&self, id: i64, trashed: bool, now: i64) -> Result<()> {
        self.exec("UPDATE task SET trashed = ?2, modified = ?3 WHERE id = ?1", params![id, trashed, now])
    }

    /// Deletes trashed tasks for good, including the contents of trashed projects.
    pub fn empty_trash(&self) -> Result<usize> {
        let tx = self.write_tx()?;
        let children = tx.execute(
            "DELETE FROM task WHERE trashed = 0 AND project_id IN (SELECT id FROM task WHERE trashed = 1 AND kind = 1)",
            [],
        )?;
        let trashed = tx.execute("DELETE FROM task WHERE trashed = 1", [])?;
        tx.execute("DELETE FROM task_tag WHERE task_id NOT IN (SELECT id FROM task)", [])?;
        tx.execute("DELETE FROM checklist_item WHERE task_id NOT IN (SELECT id FROM task)", [])?;
        tx.commit()?;
        Ok(children + trashed)
    }

    /// Sets a project's status and gives its open to-dos and headings the same one; returns how many
    /// open to-dos changed. Reopening only reopens the project itself.
    pub fn set_status_with_children(&self, id: i64, status: Status, now: i64) -> Result<usize> {
        self.in_write_tx(|| {
            let stop = (status != Status::Open).then_some(now);
            self.conn.execute(
                "UPDATE task SET status = ?2, stop_time = ?3, modified = ?4 WHERE id = ?1",
                params![id, status.code(), stop, now],
            )?;
            let mut changed = 0;
            if status != Status::Open {
                changed = self.conn.execute(
                    "UPDATE task SET status = ?2, stop_time = ?3, modified = ?3
                     WHERE project_id = ?1 AND kind = 0 AND status = 0 AND repeat_rule IS NULL",
                    params![id, status.code(), now],
                )?;
                self.conn.execute(
                    "UPDATE task SET status = ?2, stop_time = ?3, modified = ?3
                     WHERE project_id = ?1 AND kind = 2 AND status = 0",
                    params![id, status.code(), now],
                )?;
            }
            Ok(changed)
        })
    }

    /// Puts a task in exactly one container. Leaving the Inbox for a container makes it Anytime.
    pub fn move_task(&self, id: i64, destination: Destination, now: i64) -> Result<()> {
        self.in_write_tx(|| {
            let leave_inbox = "UPDATE task SET start = 1 WHERE id = ?1 AND start = 0";
            match destination {
                Destination::Inbox => {
                    self.conn.execute(
                        "UPDATE task SET project_id = NULL, area_id = NULL, heading_id = NULL,
                                start = 0, start_date = NULL, reminder = NULL, modified = ?2 WHERE id = ?1",
                        params![id, now],
                    )?;
                }
                Destination::Area(area) => {
                    self.conn.execute(
                        "UPDATE task SET project_id = NULL, heading_id = NULL, area_id = ?2, modified = ?3 WHERE id = ?1",
                        params![id, area, now],
                    )?;
                    self.conn.execute(leave_inbox, [id])?;
                }
                Destination::Project(project) => {
                    self.conn.execute(
                        "UPDATE task SET project_id = ?2, heading_id = NULL, area_id = NULL, modified = ?3 WHERE id = ?1",
                        params![id, project, now],
                    )?;
                    self.conn.execute(leave_inbox, [id])?;
                }
                Destination::Heading(heading) => {
                    self.conn.execute(
                        "UPDATE task SET heading_id = ?2, area_id = NULL,
                                project_id = (SELECT project_id FROM task WHERE id = ?2), modified = ?3
                         WHERE id = ?1",
                        params![id, heading, now],
                    )?;
                    self.conn.execute(leave_inbox, [id])?;
                }
                Destination::NoArea => {
                    self.conn.execute("UPDATE task SET area_id = NULL, modified = ?2 WHERE id = ?1", params![id, now])?;
                }
            }
            Ok(())
        })
    }

    /// Deletes a heading; its to-dos stay in the project, outside any heading.
    pub fn delete_heading(&self, id: i64, now: i64) -> Result<()> {
        self.in_write_tx(|| {
            self.conn.execute("UPDATE task SET heading_id = NULL, modified = ?2 WHERE heading_id = ?1", params![id, now])?;
            self.conn.execute("DELETE FROM task WHERE id = ?1 AND kind = 2", [id])?;
            Ok(())
        })
    }

    pub fn all_tags(&self) -> Result<Vec<Tag>> {
        let mut stmt = self.conn.prepare("SELECT id, title, idx, uid FROM tag ORDER BY idx, uid")?;
        let tags = stmt
            .query_map([], |row| {
                Ok(Tag { id: row.get(0)?, title: row.get(1)?, index: row.get(2)?, uid: row.get::<_, Option<String>>(3)?.unwrap_or_default() })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(tags)
    }

    /// (task id, tag id) pairs.
    pub fn task_tag_links(&self) -> Result<Vec<(i64, i64)>> {
        let mut stmt = self.conn.prepare("SELECT task_id, tag_id FROM task_tag ORDER BY task_id, tag_id")?;
        let links = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(links)
    }

    /// Replaces a task's tags by name; unknown names become new tags (names match case-insensitively).
    pub fn set_task_tags(&self, task: i64, names: &[String]) -> Result<()> {
        self.in_write_tx(|| {
            self.conn.execute("DELETE FROM task_tag WHERE task_id = ?1", [task])?;
            for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                let tag = ensure_tag(&self.conn, name)?;
                self.conn.execute("INSERT OR IGNORE INTO task_tag (task_id, tag_id) VALUES (?1, ?2)", params![task, tag])?;
            }
            Ok(())
        })
    }

    pub fn all_checklist_items(&self) -> Result<Vec<ChecklistItem>> {
        let mut stmt =
            self.conn.prepare("SELECT id, task_id, title, done, idx, uid FROM checklist_item ORDER BY task_id, idx, uid")?;
        let items = stmt
            .query_map([], |row| {
                Ok(ChecklistItem {
                    id: row.get(0)?,
                    task_id: row.get(1)?,
                    title: row.get(2)?,
                    done: row.get(3)?,
                    index: row.get(4)?,
                    uid: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Appends an item to a task's checklist.
    pub fn add_checklist_item(&self, task: i64, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO checklist_item (task_id, title, idx)
             VALUES (?1, ?2, (SELECT MIN(COALESCE(MAX(idx), 0), ?4) + ?3 FROM checklist_item WHERE task_id = ?1))",
            params![task, title, INDEX_STEP, MAX_INDEX_BASE],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_checklist_done(&self, item: i64, done: bool) -> Result<()> {
        self.exec("UPDATE checklist_item SET done = ?2 WHERE id = ?1", params![item, done])
    }

    pub fn rename_checklist_item(&self, item: i64, title: &str) -> Result<()> {
        self.exec("UPDATE checklist_item SET title = ?2 WHERE id = ?1", params![item, title])
    }

    pub fn delete_checklist_item(&self, item: i64) -> Result<()> {
        self.exec("DELETE FROM checklist_item WHERE id = ?1", [item])
    }

    /// Rewrites the order of these checklist items as 0, 10, 20…
    pub fn reorder_checklist(&self, ids_in_new_order: &[i64]) -> Result<()> {
        let tx = self.write_tx()?;
        for (position, id) in ids_in_new_order.iter().enumerate() {
            tx.execute("UPDATE checklist_item SET idx = ?2 WHERE id = ?1", params![id, position as i64 * INDEX_STEP])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Sets or clears a deadline; any earlier "removed from Today" mark no longer applies.
    pub fn set_deadline(&self, id: i64, deadline: Option<Day>, now: i64) -> Result<()> {
        self.exec(
            "UPDATE task SET deadline = ?2, deadline_suppressed = NULL, modified = ?3 WHERE id = ?1",
            params![id, deadline.map(day::to_text), now],
        )
    }

    /// Keeps a due deadline from pulling the task into Today (until the deadline changes).
    pub fn suppress_deadline(&self, id: i64, now: i64) -> Result<()> {
        self.exec("UPDATE task SET deadline_suppressed = deadline, modified = ?2 WHERE id = ?1", params![id, now])
    }

    /// Reads one task by primary key, or `None` if it is gone.
    pub fn find_task(&self, id: i64) -> Result<Option<Task>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, title, notes, status, start, start_date, idx, today_idx,
                    stop_time, trashed, created, modified, kind, project_id, area_id, heading_id,
                    deadline, deadline_suppressed, repeat_rule, repeat_template_id, reminder, reminded_on, uid
             FROM task WHERE id = ?1",
        )?;
        Ok(stmt.query_row([id], task_from_row).optional()?)
    }

    fn task(&self, id: i64) -> Result<Task> {
        self.find_task(id)?.with_context(|| format!("no task {id}"))
    }

    /// Makes a task repeat (creating or updating its hidden template) or, with `None`, stops it.
    /// The task itself stays as the current instance.
    pub fn set_repeat(&self, id: i64, rule: Option<&Rule>, today: Day, now: i64) -> Result<()> {
        self.in_write_tx(|| {
            let task = self.task(id)?;
            let template = if task.is_template() { Some(id) } else { task.repeat_template };
            let Some(rule) = rule else {
                if let Some(template) = template {
                    self.conn.execute("UPDATE task SET repeat_template_id = NULL WHERE repeat_template_id = ?1", [template])?;
                    self.conn.execute("DELETE FROM task WHERE id = ?1", [template])?;
                    self.conn.execute("DELETE FROM task_tag WHERE task_id = ?1", [template])?;
                    self.conn.execute("DELETE FROM checklist_item WHERE task_id = ?1", [template])?;
                }
                return Ok(());
            };
            let anchor = task.start_date.unwrap_or(today);
            let rule = &repeat::anchored(rule, anchor);
            let next = (rule.mode == RepeatMode::Schedule).then(|| repeat::next_after(rule, anchor));
            let text = repeat::to_text(rule);
            let next_text = next.map(day::to_text);
            match template {
                Some(template) => self.exec(
                    "UPDATE task SET repeat_rule = ?2, start_date = ?3, modified = ?4 WHERE id = ?1",
                    params![template, text, next_text, now],
                ),
                None => {
                    self.conn.execute(
                        "INSERT INTO task (title, notes, kind, start, start_date, project_id, area_id, heading_id,
                                           idx, reminder, repeat_rule, created, modified)
                         SELECT title, notes, 0, 2, ?2, project_id, area_id, heading_id, idx, reminder, ?3, ?4, ?4
                         FROM task WHERE id = ?1",
                        params![id, next_text, text, now],
                    )?;
                    let template = self.conn.last_insert_rowid();
                    copy_extras(&self.conn, id, template)?;
                    self.conn.execute("UPDATE task SET repeat_template_id = ?2 WHERE id = ?1", params![id, template])?;
                    Ok(())
                }
            }
        })
    }

    /// Creates the due instance of every fixed-schedule template whose next date has come (one per
    /// template; missed occurrences are skipped) and advances the templates. Returns how many were made.
    pub fn run_repeats(&self, today: Day, now: i64) -> Result<usize> {
        // IMMEDIATE takes the write lock before reading, so the app and the reminder timer can't
        // both decide an instance is missing and create it twice.
        self.in_write_tx(|| self.derived(|| self.run_repeats_locked(today, now)))
    }

    fn run_repeats_locked(&self, today: Day, now: i64) -> Result<usize> {
        let mut created = 0;
        let today_text = day::to_text(today);
        let mut stmt = self.conn.prepare_cached(
            "SELECT t.id, t.repeat_rule, t.start_date
             FROM task t
             LEFT JOIN task p ON p.id = t.project_id
             WHERE t.repeat_rule IS NOT NULL
               AND t.trashed = 0
               AND t.start_date IS NOT NULL
               AND t.start_date <= ?1
               AND (p.id IS NULL OR (p.trashed = 0 AND p.status = 0))
             ORDER BY t.id",
        )?;
        let templates: Vec<(i64, String, String)> = stmt
            .query_map([&today_text], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        for (template_id, rule_text, start_text) in templates {
            let Some(rule) = repeat::parse_rule(&rule_text).ok().flatten() else { continue };
            if rule.mode != RepeatMode::Schedule {
                continue;
            }
            let Some(start) = day::from_text(&start_text).filter(|d| *d <= today) else { continue };
            let occurrence = repeat::latest_on_or_before(&rule, start, today);
            let next = repeat::next_after(&rule, occurrence);
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM task WHERE repeat_template_id = ?1 AND start_date = ?2 AND trashed = 0)",
                params![template_id, day::to_text(occurrence)],
                |row| row.get(0),
            )?;
            if !exists && insert_instance(&self.conn, template_id, occurrence, now)?.is_some() {
                created += 1;
            }
            self.exec("UPDATE task SET start_date = ?2 WHERE id = ?1", params![template_id, day::to_text(next)])?;
        }
        Ok(created)
    }

    /// After an instance of an after-completion template is done, schedules the next one (unless an
    /// open instance already exists). Returns the new instance.
    pub fn on_completed(&self, id: i64, today: Day, now: i64) -> Result<Option<i64>> {
        self.in_write_tx(|| {
            let Some(template_id) = self.task(id)?.repeat_template else { return Ok(None) };
            let template = self.task(template_id)?;
            let Some(rule) = template.repeat_rule.as_deref().and_then(|r| repeat::parse_rule(r).ok().flatten()) else {
                return Ok(None);
            };
            if rule.mode != RepeatMode::AfterCompletion {
                return Ok(None);
            }
            let open: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM task WHERE repeat_template_id = ?1 AND status = 0 AND trashed = 0)",
                [template.id],
                |row| row.get(0),
            )?;
            if open {
                return Ok(None);
            }
            self.derived(|| Ok(insert_instance(&self.conn, template.id, repeat::next_after(&rule, today), now)?))
        })
    }

    /// Sets a to-do's reminder time; on a repeating to-do it also applies to the ones still to come.
    pub fn set_reminder(&self, id: i64, time: Option<NaiveTime>, now: i64) -> Result<()> {
        self.exec(
            "UPDATE task SET reminder = ?2, reminded_on = NULL, modified = ?3
             WHERE id = ?1 OR id = (SELECT repeat_template_id FROM task WHERE id = ?1)",
            params![id, time.map(|t| t.format("%H:%M").to_string()), now],
        )
    }

    /// Open tasks starting today whose reminder time has passed and that were not reminded today.
    pub fn due_reminders(&self, now: NaiveDateTime) -> Result<Vec<Task>> {
        let today = now.date();
        let today_text = day::to_text(today);
        let time_text = now.time().format("%H:%M").to_string();
        let mut stmt = self.conn.prepare_cached(
            "SELECT t.id, t.title, t.notes, t.status, t.start, t.start_date, t.idx, t.today_idx,
                    t.stop_time, t.trashed, t.created, t.modified, t.kind, t.project_id, t.area_id, t.heading_id,
                    t.deadline, t.deadline_suppressed, t.repeat_rule, t.repeat_template_id, t.reminder, t.reminded_on, t.uid
             FROM task t
             LEFT JOIN task p ON p.id = t.project_id
             WHERE t.status = 0
               AND t.trashed = 0
               AND t.kind != 2
               AND t.repeat_rule IS NULL
               AND t.start_date = ?1
               AND t.reminder IS NOT NULL
               AND t.reminder <= ?2
               AND (t.reminded_on IS NULL OR t.reminded_on != ?1)
               AND (p.id IS NULL OR (p.trashed = 0 AND p.status = 0))
             ORDER BY t.id",
        )?;
        let tasks = stmt.query_map(params![today_text, time_text], task_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(tasks)
    }

    pub fn mark_reminded(&self, id: i64, today: Day) -> Result<()> {
        self.set_reminded_on(id, Some(today))
    }

    pub fn set_reminded_on(&self, id: i64, day: Option<Day>) -> Result<()> {
        self.exec("UPDATE task SET reminded_on = ?2 WHERE id = ?1", params![id, day.map(day::to_text)])
    }

    pub fn reminded_on(&self, id: i64) -> Result<Option<Day>> {
        let raw: Option<String> =
            self.conn.query_row("SELECT reminded_on FROM task WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(raw.as_deref().and_then(day::from_text))
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.exec("DELETE FROM setting WHERE key = ?1", [key])
    }

    pub fn all_areas(&self) -> Result<Vec<Area>> {
        let mut stmt = self.conn.prepare("SELECT id, title, idx, uid FROM area ORDER BY idx, uid")?;
        let areas = stmt
            .query_map([], |row| {
                Ok(Area { id: row.get(0)?, title: row.get(1)?, index: row.get(2)?, uid: row.get::<_, Option<String>>(3)?.unwrap_or_default() })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(areas)
    }

    /// The tag named `title` (any case), created at the end of the tag list when missing.
    pub fn insert_tag(&self, title: &str) -> Result<i64> {
        Ok(ensure_tag(&self.conn, title)?)
    }

    pub fn insert_area(&self, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO area (title, idx) VALUES (?1, (SELECT MIN(COALESCE(MAX(idx), 0), ?3) + ?2 FROM area))",
            params![title, INDEX_STEP, MAX_INDEX_BASE],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_area(&self, id: i64, title: &str) -> Result<()> {
        self.exec("UPDATE area SET title = ?2 WHERE id = ?1", params![id, title])
    }

    /// Removes an area; its projects and loose to-dos go to the Trash.
    pub fn delete_area(&self, id: i64, now: i64) -> Result<()> {
        let tx = self.write_tx()?;
        tx.execute(
            "UPDATE task SET trashed = 1, area_id = NULL, modified = ?2 WHERE area_id = ?1",
            params![id, now],
        )?;
        tx.execute("DELETE FROM area WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Rewrites the manual order of exactly these tasks as 0, 10, 20…
    pub fn reorder(&self, ids_in_new_order: &[i64], field: OrderField) -> Result<()> {
        let sql = match field {
            OrderField::Index => "UPDATE task SET idx = ?2 WHERE id = ?1",
            OrderField::TodayIndex => "UPDATE task SET today_idx = ?2 WHERE id = ?1",
        };
        let tx = self.write_tx()?;
        for (position, id) in ids_in_new_order.iter().enumerate() {
            tx.execute(sql, params![id, position as i64 * INDEX_STEP])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves scheduled tasks whose day has come into Today, on top, oldest date first.
    pub fn promote_due(&self, today: Day, now: i64) -> Result<usize> {
        self.derived(|| self.promote_due_now(today, now))
    }

    fn promote_due_now(&self, today: Day, now: i64) -> Result<usize> {
        self.in_write_tx(|| {
            let order = promotion_order(&self.all_tasks()?, today);
            if order.is_empty() {
                return Ok(0);
            }
            let base = self.today_top(&self.conn)?.saturating_sub(order.len() as i64);
            for (i, id) in order.iter().enumerate() {
                self.conn.execute(
                    "UPDATE task SET start = ?2, today_idx = ?3, modified = ?4 WHERE id = ?1",
                    params![id, Start::Anytime.code(), base.saturating_add(i as i64), now],
                )?;
            }
            Ok(order.len())
        })
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| row.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.exec(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
    }

    /// Smallest Today position currently in use (0 when Today has never been used).
    fn today_top(&self, conn: &Connection) -> Result<i64> {
        Ok(conn.query_row(
            "SELECT COALESCE(MIN(today_idx), 0) FROM task WHERE start = 1 AND start_date IS NOT NULL",
            [],
            |row| row.get(0),
        )?)
    }

    fn exec(&self, sql: &str, params: impl rusqlite::Params) -> Result<()> {
        self.conn.execute(sql, params)?;
        Ok(())
    }
}

fn task_from_row(row: &Row) -> rusqlite::Result<Task> {
    let start_date: Option<String> = row.get(5)?;
    Ok(Task {
        id: row.get(0)?,
        title: row.get(1)?,
        notes: row.get(2)?,
        status: Status::from_code(row.get(3)?).unwrap_or(Status::Open),
        start: Start::from_code(row.get(4)?).unwrap_or(Start::Inbox),
        start_date: start_date.as_deref().and_then(day::from_text),
        index: row.get(6)?,
        today_index: row.get(7)?,
        stop_time: row.get(8)?,
        trashed: row.get(9)?,
        created: row.get(10)?,
        modified: row.get(11)?,
        kind: Kind::from_code(row.get(12)?).unwrap_or(Kind::Todo),
        project: row.get(13)?,
        area: row.get(14)?,
        heading: row.get(15)?,
        deadline: row.get::<_, Option<String>>(16)?.as_deref().and_then(day::from_text),
        deadline_suppressed: row.get::<_, Option<String>>(17)?.as_deref().and_then(day::from_text),
        repeat_rule: row.get(18)?,
        repeat_template: row.get(19)?,
        reminder: row
            .get::<_, Option<String>>(20)?
            .and_then(|t| NaiveTime::parse_from_str(&t, "%H:%M").ok()),
        reminded_on: row.get::<_, Option<String>>(21)?.as_deref().and_then(day::from_text),
        uid: row.get::<_, Option<String>>(22)?.unwrap_or_default(),
    })
}

/// Adds one instance of a repeat template, dated `date`, with the template's tags and checklist.
/// The template's copy for `date`; `None` when that copy was deleted (it isn't made again).
fn insert_instance(conn: &Connection, template: i64, date: Day, now: i64) -> rusqlite::Result<Option<i64>> {
    // The copy's id comes from the template's and the day, so devices making it make the same item.
    let template_uid: String = conn.query_row("SELECT uid FROM task WHERE id = ?1", [template], |row| row.get(0))?;
    let uid = ids::instance_uid(&template_uid, date);
    if let Some(existing) = conn.query_row("SELECT id FROM task WHERE uid = ?1", [&uid], |row| row.get(0)).optional()? {
        return Ok(Some(existing));
    }
    let deleted: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM tombstone WHERE uid = ?1)", [&uid], |row| row.get(0))?;
    if deleted {
        return Ok(None);
    }
    conn.execute(
        "INSERT INTO task (title, notes, kind, start, start_date, project_id, area_id, heading_id,
                           idx, reminder, repeat_template_id, created, modified, uid)
         SELECT title, notes, 0, 2, ?2, project_id, area_id, heading_id, idx, reminder, id, ?3, ?3, ?4
         FROM task WHERE id = ?1",
        params![template, day::to_text(date), now, uid],
    )?;
    let instance = conn.last_insert_rowid();
    copy_extras(conn, template, instance)?;
    Ok(Some(instance))
}

fn snapshot_on(conn: &Connection) -> Result<Snapshot> {
    let mut tables = Vec::new();
    for table in SNAPSHOT_TABLES {
        let mut stmt = conn.prepare(&format!("SELECT * FROM {table}"))?;
        let columns = stmt.column_count();
        let rows = stmt
            .query_map([], |row| (0..columns).map(|i| row.get::<_, rusqlite::types::Value>(i)).collect())?
            .collect::<rusqlite::Result<Vec<Vec<_>>>>()?;
        tables.push((table, rows));
    }
    Ok(Snapshot { tables })
}

fn is_empty_on(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM task)
            AND NOT EXISTS(SELECT 1 FROM area)
            AND NOT EXISTS(SELECT 1 FROM tag)
            AND NOT EXISTS(SELECT 1 FROM task_tag)
            AND NOT EXISTS(SELECT 1 FROM checklist_item)
            AND NOT EXISTS(SELECT 1 FROM setting)",
        [],
        |row| row.get(0),
    )?)
}

fn fill_missing_uids_on(conn: &Connection) -> Result<()> {
    for table in ["task", "area", "checklist_item"] {
        conn.execute(&format!("UPDATE {table} SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL"), [])?;
    }
    let tags: Vec<(i64, String)> = conn
        .prepare("SELECT id, title FROM tag WHERE uid IS NULL")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, title) in tags {
        conn.execute("UPDATE tag SET uid = ?2 WHERE id = ?1", params![id, ids::tag_uid(&title)])?;
    }
    Ok(())
}

fn column_names(conn: &Connection, table: &str) -> Result<Vec<String>> {
    Ok(conn.prepare(&format!("SELECT * FROM {table} LIMIT 0"))?.column_names().into_iter().map(str::to_string).collect())
}

/// Puts in the outbox what changed between two snapshots: items created and deleted, fields
/// updated, tag links added and removed. A row that comes back after its deletion was sent gets a
/// new id: a deleted item never comes back under its old one.
fn record_differences(conn: &Connection, before: &Snapshot, after: &Snapshot) -> Result<()> {
    use rusqlite::types::Value;
    let send = |entity: &str, uid: &str, field: Option<&str>, op: &str, old: Option<String>| {
        conn.execute(
            "INSERT INTO outbox (entity, uid, field, op, old, derived) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![entity, uid, field, op, old],
        )
    };
    fn rows_of<'a>(snapshot: &'a Snapshot, table: &str) -> &'a [Vec<rusqlite::types::Value>] {
        snapshot.tables.iter().find(|(t, _)| *t == table).map(|(_, rows)| rows.as_slice()).unwrap_or(&[])
    }
    fn by_uid(rows: &[Vec<rusqlite::types::Value>], uid_at: usize) -> HashMap<&str, &[rusqlite::types::Value]> {
        rows.iter()
            .filter_map(|row| match &row[uid_at] {
                rusqlite::types::Value::Text(uid) => Some((uid.as_str(), row.as_slice())),
                _ => None,
            })
            .collect()
    }
    let mut renamed: HashMap<String, String> = HashMap::new();
    for (table, entity, fields) in ITEM_TABLES {
        let columns = column_names(conn, table)?;
        let at = |name: &str| columns.iter().position(|c| c == name);
        let Some(uid_at) = at("uid") else { continue };
        let (old, new) = (by_uid(rows_of(before, table), uid_at), by_uid(rows_of(after, table), uid_at));
        for (&uid, &row) in &new {
            match old.get(uid) {
                None => {
                    let deleted: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM tombstone WHERE uid = ?1)", [uid], |r| r.get(0))?;
                    let uid = if deleted {
                        let fresh = ids::new_uid();
                        conn.execute(&format!("UPDATE {table} SET uid = ?2 WHERE uid = ?1"), params![uid, fresh])?;
                        renamed.insert(uid.to_string(), fresh.clone());
                        fresh
                    } else {
                        uid.to_string()
                    };
                    send(entity, &uid, None, "create", None)?;
                }
                Some(&was) => {
                    for field in fields.iter().copied() {
                        let Some(i) = at(field) else { continue };
                        if was[i] != row[i] {
                            let old = match (&was[i], field) {
                                (Value::Text(text), "notes") => Some(text.clone()),
                                _ => None,
                            };
                            send(entity, uid, Some(field), "update", old)?;
                        }
                    }
                }
            }
        }
        for &uid in old.keys().filter(|uid| !new.contains_key(*uid) && table != "tag") {
            send(entity, uid, None, "delete", None)?;
        }
    }
    let links = |snapshot: &Snapshot, renamed: &HashMap<String, String>| -> Result<HashSet<String>> {
        let uids = |table: &str| -> Result<HashMap<i64, String>> {
            let columns = column_names(conn, table)?;
            let (id_at, uid_at) = (columns.iter().position(|c| c == "id"), columns.iter().position(|c| c == "uid"));
            let (Some(id_at), Some(uid_at)) = (id_at, uid_at) else { return Ok(HashMap::new()) };
            Ok(rows_of(snapshot, table)
                .iter()
                .filter_map(|row| match (&row[id_at], &row[uid_at]) {
                    (Value::Integer(id), Value::Text(uid)) => Some((*id, renamed.get(uid).cloned().unwrap_or_else(|| uid.clone()))),
                    _ => None,
                })
                .collect())
        };
        let (tasks, tags) = (uids("task")?, uids("tag")?);
        let columns = column_names(conn, "task_tag")?;
        let (task_at, tag_at) = (columns.iter().position(|c| c == "task_id"), columns.iter().position(|c| c == "tag_id"));
        let (Some(task_at), Some(tag_at)) = (task_at, tag_at) else { return Ok(HashSet::new()) };
        Ok(rows_of(snapshot, "task_tag")
            .iter()
            .filter_map(|row| match (&row[task_at], &row[tag_at]) {
                (Value::Integer(task), Value::Integer(tag)) => Some(format!("{}:{}", tasks.get(task)?, tags.get(tag)?)),
                _ => None,
            })
            .collect())
    };
    let (old, new) = (links(before, &HashMap::new())?, links(after, &renamed)?);
    for link in new.difference(&old) {
        send(LINK, link, None, "create", None)?;
    }
    for link in old.difference(&new) {
        send(LINK, link, None, "delete", None)?;
    }
    Ok(())
}

/// The tag named `name` (any case), created at the end of the tag list when missing. Its id is its
/// name, so a tag made on two devices is one tag.
fn ensure_tag(conn: &Connection, name: &str) -> rusqlite::Result<i64> {
    // By its id first: the id is the name in lower case in any alphabet ("Über" and "über"), where
    // SQLite's NOCASE knows only A to Z.
    let uid = ids::tag_uid(name);
    let by_uid: Option<i64> = conn.query_row("SELECT id FROM tag WHERE uid = ?1", [&uid], |row| row.get(0)).optional()?;
    if let Some(id) = by_uid {
        return Ok(id);
    }
    let by_name: Option<i64> = conn.query_row("SELECT id FROM tag WHERE title = ?1 COLLATE NOCASE", [name], |row| row.get(0)).optional()?;
    if let Some(id) = by_name {
        return Ok(id);
    }
    // Tags are never deleted by sync, so a name's id is always free unless this database holds a tag
    // from before tags were names (then any id will do).
    let taken: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM tag WHERE uid = ?1)", [&uid], |row| row.get(0))?;
    let uid = if taken { ids::new_uid() } else { uid };
    conn.execute(
        "INSERT INTO tag (title, idx, uid) VALUES (?1, (SELECT MIN(COALESCE(MAX(idx), 0), ?4) + ?2 FROM tag), ?3)",
        params![name, INDEX_STEP, uid, MAX_INDEX_BASE],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Copies tags and checklist items (unchecked) from one task to another.
fn copy_extras(conn: &Connection, from: i64, to: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO task_tag (task_id, tag_id) SELECT ?2, tag_id FROM task_tag WHERE task_id = ?1",
        params![from, to],
    )?;
    let to_uid: String = conn.query_row("SELECT uid FROM task WHERE id = ?1", [to], |row| row.get(0))?;
    let items: Vec<(String, String, i64)> = conn
        .prepare("SELECT uid, title, idx FROM checklist_item WHERE task_id = ?1 ORDER BY idx, uid")?
        .query_map([from], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (item, title, idx) in items {
        conn.execute(
            "INSERT OR IGNORE INTO checklist_item (task_id, title, done, idx, uid) VALUES (?1, ?2, 0, ?3, ?4)",
            params![to, title, idx, ids::checklist_copy_uid(&to_uid, &item)],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
