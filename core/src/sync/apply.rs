//! Applying other devices' changes, field by field: the newer stamp wins (equal stamps: the larger
//! value), so the same changes in any order, any number of times, give the same list. A delete is
//! final. A change waits for the items it refers to; a reference to a deleted item is dropped.
//! Notes edited on two devices are merged line by line.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use rusqlite::types::Value as Sql;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use super::capture::ITEM_TABLES;
use super::clock::{derived_from, Hlc, Stamp};
use super::format::{self, Change, Item, Kind, Op, PRESENT};
use super::merge3;
use crate::store::Store;

/// What one `apply` did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Items created or changed.
    pub changed: usize,
    /// Items deleted, trashed, completed or canceled.
    pub removed: usize,
    /// Notes merged from two edits (the merged text goes out as a new change).
    pub merged_notes: usize,
    /// Changes that couldn't be applied (a value of the wrong kind, a missing name): left out,
    /// never stopping the rest.
    pub skipped: usize,
}

/// Applies `changes` in one transaction, without recording them as this device's own.
pub fn apply(store: &Store, changes: &[Change], hlc: &mut Hlc) -> Result<Applied> {
    apply_then(store, changes, hlc, |_| Ok(()))
}

/// Applies a file's changes and records how far that device's files are read (`seen:<device>`) in
/// the same transaction: a file is never applied without it being known, so never applied twice.
pub fn apply_file(store: &Store, changes: &[Change], hlc: &mut Hlc, device: &str, number: u64) -> Result<Applied> {
    apply_then(store, changes, hlc, |conn| {
        conn.execute(
            "INSERT INTO sync_state (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = CAST(MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER)) AS TEXT)",
            params![format!("seen:{device}"), number.to_string()],
        )?;
        Ok(())
    })
}

fn apply_then(store: &Store, changes: &[Change], hlc: &mut Hlc, then: impl FnOnce(&Connection) -> Result<()>) -> Result<Applied> {
    store.without_capture(|| {
        let tx = store.write_tx()?;
        let mut applied = Applied::default();
        for change in changes {
            hlc.observe(&change.stamp);
            if let Some(Outcome::Waiting(uid)) = apply_alone(&tx, change, &mut applied)? {
                let line = serde_json::to_string(change)?;
                tx.execute("DELETE FROM pending WHERE line = ?1", [&line])?;
                tx.execute("INSERT INTO pending (uid, line) VALUES (?1, ?2)", params![uid, line])?;
            }
        }
        retry_pending(&tx, &mut applied)?;
        then(&tx)?;
        tx.commit()?;
        Ok(applied)
    })
}

/// The whole list by uid: every item's fields (as in files) with their stamps.
pub fn items(store: &Store) -> Result<BTreeMap<String, Item>> {
    store.in_read_tx(|| {
        let conn = store.conn();
        let stamp_rows: Vec<(String, String, String)> = conn
            .prepare("SELECT uid, field, stamp FROM field_stamp")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let stamps: HashMap<(String, String), Stamp> = stamp_rows
            .into_iter()
            .filter_map(|(uid, field, stamp)| Some(((uid, field), stamp.parse().ok()?)))
            .collect();
        let stamp_of = |uid: &str, field: &str| stamps.get(&(uid.to_string(), field.to_string())).cloned().unwrap_or_else(zero);
        let uids = |table: &str| -> Result<HashMap<i64, String>> {
            Ok(conn
                .prepare(&format!("SELECT id, uid FROM {table}"))?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?)
        };
        let refs: HashMap<&str, HashMap<i64, String>> = HashMap::from([("task", uids("task")?), ("area", uids("area")?)]);
        let mut out = BTreeMap::new();
        for (table, _, columns) in ITEM_TABLES {
            let sql = format!("SELECT uid, {} FROM {table}", columns.join(", "));
            let mut stmt = conn.prepare(&sql)?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let Some(uid) = row.get::<_, Option<String>>(0)? else { continue };
                let mut fields = BTreeMap::new();
                for (i, column) in columns.iter().enumerate() {
                    let field = format::field_name(column);
                    let value = match (format::reference_table(field), row.get::<_, Sql>(i + 1)?) {
                        (Some(target), Sql::Integer(id)) => refs[target].get(&id).map_or(Value::Null, |u| json!(u)),
                        (_, sql) => to_json(sql),
                    };
                    fields.insert(field.to_string(), (value, stamp_of(&uid, field)));
                }
                out.insert(uid, Item { kind: kind_of(table), fields });
            }
        }
        let links: HashSet<String> = conn
            .prepare("SELECT t.uid || ':' || g.uid FROM task_tag l JOIN task t ON t.id = l.task_id JOIN tag g ON g.id = l.tag_id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        // Every tag link with a stamp, on or off: a removal must reach a device that knew it on.
        let mut all_links: HashSet<String> = stamps
            .keys()
            .filter(|(uid, field)| field == PRESENT && uid.contains(':'))
            .map(|(uid, _)| uid.clone())
            .collect();
        all_links.extend(links.iter().cloned());
        for link in all_links {
            let present = links.contains(&link);
            let stamp = stamp_of(&link, PRESENT);
            out.insert(link, Item { kind: Kind::Link, fields: BTreeMap::from([(PRESENT.to_string(), (json!(present), stamp))]) });
        }
        Ok(out)
    })
}

/// An item's synced fields as they are now, named as in files (references as uids).
pub(crate) fn fields_now(conn: &Connection, table: &str, id: i64) -> Result<serde_json::Map<String, Value>> {
    let columns = columns_of(table);
    let mut fields = serde_json::Map::with_capacity(columns.len());
    if columns.is_empty() {
        return Ok(fields);
    }
    let sql = format!("SELECT {} FROM {table} WHERE id = ?1", columns.join(", "));
    let mut stmt = conn.prepare_cached(&sql)?;
    let raw: Vec<Sql> = stmt.query_row([id], |row| (0..columns.len()).map(|i| row.get::<_, Sql>(i)).collect())?;
    for (column, value) in columns.iter().zip(raw) {
        let field = format::field_name(column);
        let json_val = match (format::reference_table(field), value) {
            (Some(target), Sql::Integer(other)) => uid_of(conn, target, other)?.map_or(Value::Null, |u| json!(u)),
            (_, v) => to_json(v),
        };
        fields.insert(field.to_string(), json_val);
    }
    Ok(fields)
}

/// Applies a checkpoint: each item as a create at its oldest stamp, then each field at its own
/// stamp, so it merges field by field with what is here; then its deletions and the changes it
/// carries that still wait.
pub fn apply_checkpoint(store: &Store, checkpoint: &super::format::Checkpoint, hlc: &mut Hlc) -> Result<Applied> {
    let mut changes: Vec<Change> = checkpoint.items.iter().flat_map(|(uid, item)| item_changes(uid, item)).collect();
    for (uid, stamp) in &checkpoint.tombstones {
        changes.push(Change { stamp: stamp.clone(), uid: uid.clone(), kind: Kind::Task, op: Op::Delete, fields: Default::default(), base_notes: None });
    }
    changes.extend(checkpoint.pending.iter().cloned());
    apply(store, &changes, hlc)
}

/// An item with per-field stamps as changes: a create at its oldest stamp, then each field at its
/// own stamp (so it merges field by field with whatever is there).
pub fn item_changes(uid: &str, item: &Item) -> Vec<Change> {
    let mut changes = Vec::new();
    let oldest = item.fields.values().map(|(_, s)| s).min().cloned().unwrap_or_else(zero);
    if item.kind != Kind::Link {
        let fields = item.fields.iter().map(|(f, (v, _))| (f.clone(), v.clone())).collect();
        changes.push(Change { stamp: oldest, uid: uid.to_string(), kind: item.kind, op: Op::Create, fields, base_notes: None });
    }
    for (field, (value, stamp)) in &item.fields {
        let fields = serde_json::Map::from_iter([(field.clone(), value.clone())]);
        changes.push(Change { stamp: stamp.clone(), uid: uid.to_string(), kind: item.kind, op: Op::Update, fields, base_notes: None });
    }
    changes
}

/// Whether a change was applied (or dropped for good), or waits for an item it refers to.
enum Outcome {
    Done,
    Waiting(String),
}

fn retry_pending(conn: &Connection, applied: &mut Applied) -> Result<()> {
    loop {
        let rows: Vec<(i64, String)> = conn
            .prepare_cached("SELECT seq, line FROM pending ORDER BY seq")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if rows.is_empty() {
            return Ok(());
        }
        let mut progress = false;
        for (seq, line) in rows {
            let Ok(change) = serde_json::from_str::<Change>(&line) else {
                // Corrupt row in `pending`: drop it and count it skipped so sync never bricks.
                conn.prepare_cached("DELETE FROM pending WHERE seq = ?1")?.execute([seq])?;
                applied.skipped += 1;
                progress = true;
                continue;
            };
            if !matches!(apply_alone(conn, &change, applied)?, Some(Outcome::Waiting(_))) {
                conn.prepare_cached("DELETE FROM pending WHERE seq = ?1")?.execute([seq])?;
                progress = true;
            }
        }
        if !progress {
            return Ok(());
        }
    }
}

/// Whether a SQLite error reflects a storage/system/lock failure rather than bad change data:
/// those must abort the transaction so the file is retried rather than permanently lost.
fn is_storage_error(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::SqliteFailure(f, _)) if matches!(
                f.code,
                rusqlite::ErrorCode::DiskFull
                    | rusqlite::ErrorCode::SystemIoFailure
                    | rusqlite::ErrorCode::OutOfMemory
                    | rusqlite::ErrorCode::DatabaseBusy
                    | rusqlite::ErrorCode::DatabaseLocked
                    | rusqlite::ErrorCode::DatabaseCorrupt
                    | rusqlite::ErrorCode::NotADatabase
                    | rusqlite::ErrorCode::ReadOnly
                    | rusqlite::ErrorCode::PermissionDenied
                    | rusqlite::ErrorCode::CannotOpen
                    | rusqlite::ErrorCode::InternalMalfunction
            )
        )
    })
}

/// Applies one change on its own: when the database refuses the data (e.g. constraint error), it is
/// left out (counted in `skipped`) and the changes around it still apply. Storage/IO errors abort
/// the transaction so the file is retried later. `None`: left out.
fn apply_alone(conn: &Connection, change: &Change, applied: &mut Applied) -> Result<Option<Outcome>> {
    conn.execute_batch("SAVEPOINT one_change")?;
    match apply_one(conn, change, applied) {
        Ok(outcome) => {
            conn.execute_batch("RELEASE one_change")?;
            Ok(Some(outcome))
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK TO one_change; RELEASE one_change");
            if is_storage_error(&err) {
                return Err(err);
            }
            applied.skipped += 1;
            Ok(None)
        }
    }
}

fn zero() -> Stamp {
    Stamp { ms: 0, counter: 0, device: String::new(), derived: false }
}

pub(crate) fn table_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Task => "task",
        Kind::Area => "area",
        Kind::Tag => "tag",
        Kind::Checklist => "checklist_item",
        Kind::Link => "task_tag",
    }
}

fn kind_of(table: &str) -> Kind {
    match table {
        "area" => Kind::Area,
        "tag" => Kind::Tag,
        "checklist_item" => Kind::Checklist,
        _ => Kind::Task,
    }
}

pub(crate) fn columns_of(table: &str) -> &'static [&'static str] {
    ITEM_TABLES.iter().find(|(t, _, _)| *t == table).map_or(&[], |(_, _, c)| c)
}

fn to_sql(value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(|| Sql::Real(n.as_f64().unwrap_or_default()), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn to_json(value: Sql) -> Value {
    match value {
        Sql::Null | Sql::Blob(_) => Value::Null,
        Sql::Integer(i) => json!(i),
        Sql::Real(f) => json!(f),
        Sql::Text(s) => json!(s),
    }
}

/// Newer stamp wins; equal stamps: the larger value (as canonical JSON), the same on every device.
fn wins(stamp: &Stamp, value: &Value, local_stamp: Option<&Stamp>, local: &Value) -> bool {
    match local_stamp {
        None => true,
        Some(ls) => match stamp.cmp(ls) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => {
                let (theirs, ours) = (value.to_string(), local.to_string());
                theirs > ours
            }
        },
    }
}

fn tombstone_of(conn: &Connection, uid: &str) -> Result<Option<Stamp>> {
    let mut stmt = conn.prepare_cached("SELECT stamp FROM tombstone WHERE uid = ?1")?;
    let stamp: Option<String> = stmt.query_row([uid], |r| r.get(0)).optional()?;
    Ok(stamp.and_then(|s| s.parse().ok()))
}

pub(crate) fn bury(conn: &Connection, uid: &str, stamp: &Stamp) -> Result<()> {
    conn.prepare_cached("INSERT OR IGNORE INTO tombstone (uid, stamp) VALUES (?1, ?2)")?
        .execute(params![uid, stamp.to_string()])?;
    Ok(())
}

pub(crate) fn stamp_of(conn: &Connection, uid: &str, field: &str) -> Result<Option<Stamp>> {
    let mut stmt = conn.prepare_cached("SELECT stamp FROM field_stamp WHERE uid = ?1 AND field = ?2")?;
    let stamp: Option<String> = stmt.query_row([uid, field], |r| r.get(0)).optional()?;
    Ok(stamp.and_then(|s| s.parse().ok()))
}

pub(crate) fn set_stamp(conn: &Connection, uid: &str, field: &str, stamp: &Stamp) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO field_stamp (uid, field, stamp) VALUES (?1, ?2, ?3)
         ON CONFLICT(uid, field) DO UPDATE SET stamp = excluded.stamp",
    )?
    .execute(params![uid, field, stamp.to_string()])?;
    Ok(())
}

pub(crate) fn id_of(conn: &Connection, table: &str, uid: &str) -> Result<Option<i64>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT id FROM {table} WHERE uid = ?1"))?;
    Ok(stmt.query_row([uid], |r| r.get(0)).optional()?)
}

fn uid_of(conn: &Connection, table: &str, id: i64) -> Result<Option<String>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT uid FROM {table} WHERE id = ?1"))?;
    Ok(stmt.query_row([id], |r| r.get(0)).optional()?.flatten())
}

/// A field's current value as in files (references as the other item's uid).
fn current(conn: &Connection, table: &str, id: i64, column: &str) -> Result<Value> {
    let mut stmt = conn.prepare_cached(&format!("SELECT {column} FROM {table} WHERE id = ?1"))?;
    let value: Sql = stmt.query_row([id], |r| r.get(0))?;
    Ok(match (format::reference_table(format::field_name(column)), value) {
        (Some(target), Sql::Integer(other)) => uid_of(conn, target, other)?.map_or(Value::Null, |u| json!(u)),
        (_, value) => to_json(value),
    })
}

/// Sets one field if the change wins over what is there: `None` when it lost, else whether the
/// value changed.
#[allow(clippy::too_many_arguments)]
fn set_field(conn: &Connection, table: &str, id: i64, uid: &str, column: &str, value: &Value, sql: &Sql, stamp: &Stamp) -> Result<Option<bool>> {
    let field = format::field_name(column);
    let local = current(conn, table, id, column)?;
    if !wins(stamp, value, stamp_of(conn, uid, field)?.as_ref(), &local) {
        return Ok(None);
    }
    conn.prepare_cached(&format!("UPDATE {table} SET {column} = ?2 WHERE id = ?1"))?.execute(params![id, sql])?;
    set_stamp(conn, uid, field, stamp)?;
    Ok(Some(local != *value))
}

fn apply_one(conn: &Connection, change: &Change, applied: &mut Applied) -> Result<Outcome> {
    if change.kind == Kind::Link {
        return apply_link(conn, change, applied);
    }
    let table = table_of(change.kind);
    let uid = change.uid.clone();
    if uid.is_empty() || uid.contains(':') {
        anyhow::bail!("invalid uid {uid:?}");
    }
    // Tags are names: never deleted (so a name is always the same tag on every device).
    if tombstone_of(conn, &uid)?.is_some() || (change.kind == Kind::Tag && change.op == Op::Delete) {
        return Ok(Outcome::Done);
    }
    let id = id_of(conn, table, &uid)?;
    if change.op == Op::Delete {
        bury(conn, &uid, &change.stamp)?;
        // Wherever the item is (a checkpoint's deletions don't say what kind of item they were).
        // Tags are never deleted, even if a tombstone lists one.
        for (table, _, _) in ITEM_TABLES {
            if table == "tag" {
                continue;
            }
            if let Some(id) = id_of(conn, table, &uid)? {
                delete_row(conn, table, id, &change.stamp)?;
                applied.removed += 1;
                break;
            }
        }
        return Ok(Outcome::Done);
    }
    // Fields as columns; references to the other item's local id. A reference to a deleted item is
    // dropped (with its consequences below); one to an item not here yet waits for it.
    let mut values: Vec<(&'static str, Value, Sql)> = Vec::new();
    let mut gone: Vec<(&'static str, Stamp)> = Vec::new();
    for (field, value) in &change.fields {
        let column = format::column_name(field);
        let Some(column) = columns_of(table).iter().copied().find(|c| *c == column) else { continue };
        // Only a field's own name counts: `project_id` is not how files name `project`.
        if format::field_name(column) != field {
            continue;
        }
        match (format::reference_table(field), value) {
            (Some(target), Value::String(other)) => {
                if let Some(other_id) = id_of(conn, target, other)? {
                    values.push((column, value.clone(), Sql::Integer(other_id)));
                } else if let Some(tomb) = tombstone_of(conn, other)? {
                    if table == "checklist_item" {
                        // A checklist item can't be without its to-do: it goes with it.
                        let cause = derived_from(&change.stamp.clone().max(tomb));
                        bury(conn, &uid, &cause)?;
                        if let Some(id) = id {
                            delete_row(conn, table, id, &cause)?;
                        }
                        return Ok(Outcome::Done);
                    }
                    values.push((column, Value::Null, Sql::Null));
                    gone.push((column, tomb));
                } else {
                    return Ok(Outcome::Waiting(other.clone()));
                }
            }
            // A checklist item always has a to-do: a missing one is not written.
            (Some(_), _) if table == "checklist_item" => {}
            (Some(_), _) => values.push((column, Value::Null, Sql::Null)),
            // A value of the wrong kind is left out: the list must always open.
            (None, value) if !crate::store::value_fits(table, column, value) => {}
            (None, value) => values.push((column, value.clone(), to_sql(value))),
        }
    }
    let id = match id {
        Some(id) => id,
        None if change.op == Op::Update => return Ok(Outcome::Waiting(uid)),
        None => {
            if table == "tag" && name_taken(conn, &values)? {
                // A tag's id is its name, so this can't happen; never break sync over it.
                return Ok(Outcome::Done);
            }
            let id = insert_row(conn, table, &uid, &values, &change.stamp)?;
            applied.changed += 1;
            repair(conn, table, id, &uid, &gone, &change.stamp)?;
            return Ok(Outcome::Done);
        }
    };
    let mut changed = false;
    let mut won: Vec<&str> = Vec::new();
    for (column, value, sql) in &values {
        if *column == "notes"
            && let Some(base) = &change.base_notes
            && let Some(merged) = merge_notes(conn, id, &uid, base, value, &change.stamp)?
        {
            if merged {
                applied.merged_notes += 1;
                changed = true;
            }
            continue;
        }
        match set_field(conn, table, id, &uid, column, value, sql, &change.stamp)? {
            Some(true) => {
                won.push(column);
                changed = true;
                count_removal(table, column, value, applied);
            }
            Some(false) => won.push(column),
            None => {}
        }
    }
    if changed {
        applied.changed += 1;
    }
    // Consequences only of references that took effect (an older move into a deleted project
    // changes nothing).
    let gone: Vec<(&str, Stamp)> = gone.into_iter().filter(|(column, _)| won.contains(column)).collect();
    repair(conn, table, id, &uid, &gone, &change.stamp)?;
    Ok(Outcome::Done)
}

fn count_removal(table: &str, column: &str, value: &Value, applied: &mut Applied) {
    let removal = match column {
        "trashed" => value.as_i64() == Some(1) || value.as_bool() == Some(true),
        "status" => value.as_i64().is_some_and(|s| s != 0),
        _ => false,
    };
    if table == "task" && removal {
        applied.removed += 1;
    }
}

fn insert_row(conn: &Connection, table: &str, uid: &str, values: &[(&str, Value, Sql)], stamp: &Stamp) -> Result<i64> {
    let mut columns: Vec<&str> = values.iter().map(|(c, _, _)| *c).collect();
    let mut sql: Vec<Sql> = values.iter().map(|(_, _, s)| s.clone()).collect();
    if table == "task" {
        for required in ["created", "modified"] {
            if !columns.contains(&required) {
                columns.push(required);
                sql.push(Sql::Integer(0));
            }
        }
    }
    columns.push("uid");
    sql.push(Sql::Text(uid.to_string()));
    let placeholders = vec!["?"; columns.len()].join(", ");
    conn.execute(&format!("INSERT INTO {table} ({}) VALUES ({placeholders})", columns.join(", ")), rusqlite::params_from_iter(sql))?;
    let id = conn.last_insert_rowid();
    for (column, _, _) in values {
        set_stamp(conn, uid, format::field_name(column), stamp)?;
    }
    Ok(id)
}

/// Whether a tag with the incoming tag's name (any case) is already here under another id.
fn name_taken(conn: &Connection, values: &[(&str, Value, Sql)]) -> Result<bool> {
    let Some(title) = values.iter().find(|(c, _, _)| *c == "title").and_then(|(_, v, _)| v.as_str()) else { return Ok(false) };
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM tag WHERE title = ?1 COLLATE NOCASE)", [title], |r| r.get(0))?)
}

/// Two edits of the same notes: merged against the text both started from, and the merged text
/// queued to go out (as a plain newest-wins change, so every device ends with one version).
/// `Some(true)`: merged; `Some(false)`: this edit was merged here already (applied again);
/// `None`: not two edits, the change applies as any other.
fn merge_notes(conn: &Connection, id: i64, uid: &str, base: &str, value: &Value, stamp: &Stamp) -> Result<Option<bool>> {
    let (Some(theirs), Value::String(local)) = (value.as_str(), current(conn, "task", id, "notes")?) else { return Ok(None) };
    let Some(local_stamp) = stamp_of(conn, uid, "notes")? else { return Ok(None) };
    if local == base || local == theirs {
        return Ok(None);
    }
    // The notes carry this very change's stamp but other words: it was merged into them before.
    if *stamp == local_stamp {
        return Ok(Some(false));
    }
    let merged = if *stamp < local_stamp { merge3::merge(base, theirs, &local) } else { merge3::merge(base, &local, theirs) };
    if merged == local {
        return Ok(Some(false));
    }
    conn.execute("UPDATE task SET notes = ?2 WHERE id = ?1", params![id, merged])?;
    set_stamp(conn, uid, "notes", stamp.max(&local_stamp))?;
    conn.execute("INSERT INTO outbox (entity, uid, field, op, derived) VALUES ('task', ?1, 'notes', 'update', 0)", [uid])?;
    Ok(Some(true))
}

/// What follows from a reference to a deleted item, the same on every device whichever arrived
/// first. Most items only lose the reference (done before this: a to-do keeps its place in time,
/// a heading without its project is no longer shown); a checklist item, which never moves to
/// another to-do, goes with its to-do. Stamped from the later of the two causes.
fn repair(conn: &Connection, table: &str, id: i64, uid: &str, gone: &[(&str, Stamp)], stamp: &Stamp) -> Result<()> {
    for (column, tomb) in gone {
        if (table, *column) == ("checklist_item", "task_id") {
            let cause = derived_from(stamp.max(tomb));
            bury(conn, uid, &cause)?;
            delete_row(conn, table, id, &cause)?;
        }
    }
    Ok(())
}

/// Deletes a row here and what can't exist without it.
fn delete_row(conn: &Connection, table: &str, id: i64, stamp: &Stamp) -> Result<()> {
    match table {
        "task" => {
            let items: Vec<(i64, String)> = conn
                .prepare("SELECT id, uid FROM checklist_item WHERE task_id = ?1")?
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (item, item_uid) in items {
                bury(conn, &item_uid, &derived_from(stamp))?;
                conn.execute("DELETE FROM checklist_item WHERE id = ?1", [item])?;
            }
            conn.execute("DELETE FROM task_tag WHERE task_id = ?1", [id])?;
            // What is still inside only loses the reference (its stamp stays): a newer move still
            // wins, and nothing here depends on whether the move or the deletion came first.
            conn.execute("UPDATE task SET project_id = NULL WHERE project_id = ?1", [id])?;
            conn.execute("UPDATE task SET heading_id = NULL WHERE heading_id = ?1", [id])?;
            conn.execute("UPDATE task SET repeat_template_id = NULL WHERE repeat_template_id = ?1", [id])?;
            conn.execute("DELETE FROM task WHERE id = ?1", [id])?;
        }
        "area" => {
            conn.execute("UPDATE task SET area_id = NULL WHERE area_id = ?1", [id])?;
            conn.execute("DELETE FROM area WHERE id = ?1", [id])?;
        }
        "tag" => {
            conn.execute("DELETE FROM task_tag WHERE tag_id = ?1", [id])?;
            conn.execute("DELETE FROM tag WHERE id = ?1", [id])?;
        }
        _ => {
            conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id])?;
        }
    }
    Ok(())
}

/// A tag on a to-do: on or off, newest wins; never deleted for good.
fn apply_link(conn: &Connection, change: &Change, applied: &mut Applied) -> Result<Outcome> {
    let Some((task, tag)) = change.uid.split_once(':') else { return Ok(Outcome::Done) };
    let tag = tag.to_string();
    if tombstone_of(conn, task)?.is_some() || tombstone_of(conn, &tag)?.is_some() {
        return Ok(Outcome::Done);
    }
    let present = match change.op {
        Op::Delete => false,
        Op::Create => true,
        Op::Update => change.fields.get(PRESENT).and_then(Value::as_bool).unwrap_or(true),
    };
    let Some(task_id) = id_of(conn, "task", task)? else { return Ok(Outcome::Waiting(task.to_string())) };
    let Some(tag_id) = id_of(conn, "tag", &tag)? else { return Ok(Outcome::Waiting(tag)) };
    let key = format!("{task}:{tag}");
    let here: bool =
        conn.query_row("SELECT EXISTS(SELECT 1 FROM task_tag WHERE task_id = ?1 AND tag_id = ?2)", [task_id, tag_id], |r| r.get(0))?;
    if !wins(&change.stamp, &json!(present), stamp_of(conn, &key, PRESENT)?.as_ref(), &json!(here)) {
        return Ok(Outcome::Done);
    }
    if present {
        conn.execute("INSERT OR IGNORE INTO task_tag (task_id, tag_id) VALUES (?1, ?2)", [task_id, tag_id])?;
    } else {
        conn.execute("DELETE FROM task_tag WHERE task_id = ?1 AND tag_id = ?2", [task_id, tag_id])?;
    }
    set_stamp(conn, &key, PRESENT, &change.stamp)?;
    if present != here {
        applied.changed += 1;
    }
    Ok(Outcome::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::clock::Stamp;
    use crate::sync::format::{Kind, Op};
    use serde_json::{json, Map, Value};

    fn at(ms: i64, device: &str) -> Stamp {
        Stamp { ms, counter: 0, device: device.into(), derived: false }
    }

    fn change(uid: &str, kind: Kind, op: Op, fields: Value, stamp: Stamp) -> Change {
        let fields: Map<String, Value> = fields.as_object().cloned().unwrap_or_default();
        Change { stamp, uid: uid.into(), kind, op, fields, base_notes: None }
    }

    fn task(uid: &str, title: &str, ms: i64) -> Change {
        change(uid, Kind::Task, Op::Create, json!({"title": title, "notes": "", "status": 0, "start": 0, "created": 1, "modified": 1}), at(ms, "R"))
    }

    fn set(uid: &str, field: &str, value: Value, ms: i64, device: &str) -> Change {
        change(uid, Kind::Task, Op::Update, json!({ field: value }), at(ms, device))
    }

    fn store() -> (Store, Hlc) {
        (Store::in_memory().unwrap(), Hlc::new("Me", None))
    }

    type List = BTreeMap<String, BTreeMap<String, Value>>;

    fn values(store: &Store) -> List {
        items(store)
            .unwrap()
            .into_iter()
            .map(|(uid, item)| (uid, item.fields.into_iter().map(|(f, (v, _))| (f, v)).collect()))
            .collect()
    }

    fn title(store: &Store, uid: &str) -> Option<Value> {
        values(store).get(uid).and_then(|f| f.get("title").cloned())
    }

    #[test]
    fn newer_field_wins() {
        let (s, mut clock) = store();
        apply(&s, &[task("A", "Call mom", 10)], &mut clock).unwrap();
        apply(&s, &[set("A", "title", json!("Call dad"), 20, "R")], &mut clock).unwrap();
        assert_eq!(title(&s, "A"), Some(json!("Call dad")));
        apply(&s, &[set("A", "title", json!("Older"), 15, "P")], &mut clock).unwrap();
        assert_eq!(title(&s, "A"), Some(json!("Call dad")), "an older change loses");
        assert!(clock.next(0) > at(20, "R"), "the clock moved past what it saw");
    }

    #[test]
    fn equal_stamps_pick_the_larger_value() {
        let a = set("A", "title", json!("Apple"), 20, "R");
        let b = set("A", "title", json!("Banana"), 20, "R");
        let (one, mut c1) = store();
        let (two, mut c2) = store();
        apply(&one, &[task("A", "x", 10), a.clone(), b.clone()], &mut c1).unwrap();
        apply(&two, &[task("A", "x", 10), b, a], &mut c2).unwrap();
        assert_eq!(title(&one, "A"), Some(json!("Banana")));
        assert_eq!(values(&one), values(&two));
    }

    #[test]
    fn applying_twice_changes_nothing() {
        let batch = [task("A", "Call mom", 10), set("A", "notes", json!("Sunday"), 12, "R")];
        let (s, mut clock) = store();
        apply(&s, &batch, &mut clock).unwrap();
        let once = items(&s).unwrap();
        apply(&s, &batch, &mut clock).unwrap();
        assert_eq!(items(&s).unwrap(), once);
    }

    #[test]
    fn values_of_the_wrong_kind_are_left_out() {
        // Another program (or a damaged writer) must never make the list unopenable.
        let (s, mut clock) = store();
        apply(&s, &[task("A", "Call mom", 10)], &mut clock).unwrap();
        let odd = [
            set("A", "index", json!(1.5), 20, "X"),
            set("A", "status", json!("done"), 21, "X"),
            set("A", "created", json!(1e300), 22, "X"),
            set("A", "start_date", json!("soon"), 23, "X"),
            set("A", "reminder", json!(7), 24, "X"),
            set("A", "title", json!(null), 25, "X"),
            set("A", "notes", json!(["a list"]), 26, "X"),
        ];
        apply(&s, &odd, &mut clock).unwrap();
        assert!(crate::view::load_world(&s).is_ok(), "the list still opens");
        assert_eq!(title(&s, "A"), Some(json!("Call mom")));
        apply(&s, &[change("B", Kind::Task, Op::Create, json!({"title": "Odd", "idx": 2.5, "status": "x"}), at(30, "X"))], &mut clock).unwrap();
        assert!(crate::view::load_world(&s).is_ok());
        assert_eq!(title(&s, "B"), Some(json!("Odd")), "the fields that fit are kept");
    }

    #[test]
    fn a_reference_named_by_its_column_is_left_out() {
        // A reference is another item's uid under its field name; a raw local id would point at
        // whatever has that id here, or at nothing.
        let (s, mut clock) = store();
        apply(&s, &[task("A", "Call mom", 10)], &mut clock).unwrap();
        for column in ["project_id", "area_id", "heading_id", "repeat_template_id"] {
            apply(&s, &[set("A", column, json!(999), 20, "X")], &mut clock).unwrap();
        }
        apply(&s, &[change("C", Kind::Checklist, Op::Create, json!({"title": "x", "task_id": 999}), at(30, "X"))], &mut clock).unwrap();
        assert_eq!(s.integrity_check().unwrap(), "ok");
    }

    #[test]
    fn a_change_that_cannot_be_applied_never_stops_the_rest() {
        let (s, mut clock) = store();
        let nameless_tag = change("T", Kind::Tag, Op::Create, json!({"idx": 1}), at(10, "X"));
        let applied = apply(&s, &[nameless_tag, task("B", "Buy milk", 11)], &mut clock).unwrap();
        assert_eq!(title(&s, "B"), Some(json!("Buy milk")));
        assert_eq!(applied.skipped, 1);
    }

    #[test]
    fn order_does_not_matter() {
        let batch = vec![
            task("A", "Call mom", 10),
            set("A", "title", json!("Call dad"), 30, "R"),
            set("A", "start", json!(1), 25, "P"),
            task("B", "Buy milk", 11),
            set("B", "title", json!("Buy bread"), 12, "P"),
            change("B", Kind::Task, Op::Delete, json!({}), at(40, "R")),
        ];
        let (first, mut c1) = store();
        apply(&first, &batch, &mut c1).unwrap();
        for order in [[5, 4, 3, 2, 1, 0], [2, 0, 5, 1, 3, 4], [1, 3, 0, 5, 2, 4]] {
            let (s, mut clock) = store();
            let shuffled: Vec<Change> = order.iter().map(|&i| batch[i].clone()).collect();
            apply(&s, &shuffled, &mut clock).unwrap();
            assert_eq!(values(&s), values(&first), "order {order:?}");
        }
    }

    #[test]
    fn delete_is_final() {
        let (s, mut clock) = store();
        apply(&s, &[task("A", "Call mom", 10), change("A", Kind::Task, Op::Delete, json!({}), at(20, "R"))], &mut clock).unwrap();
        apply(&s, &[set("A", "title", json!("Too late"), 30, "P")], &mut clock).unwrap();
        assert_eq!(title(&s, "A"), None);
        let applied = apply(&s, &[task("A", "Back again", 40)], &mut clock).unwrap();
        assert_eq!((title(&s, "A"), applied.changed), (None, 0), "never comes back");
    }

    #[test]
    fn create_of_existing_merges() {
        let (s, mut clock) = store();
        let mut late = task("A", "Newer title", 30);
        late.fields.insert("notes".into(), json!("from the phone"));
        apply(&s, &[task("A", "Call mom", 10), set("A", "notes", json!("newest notes"), 40, "R"), late], &mut clock).unwrap();
        let fields = &values(&s)["A"];
        assert_eq!((fields["title"].clone(), fields["notes"].clone()), (json!("Newer title"), json!("newest notes")));
    }

    #[test]
    fn update_waits_for_its_create() {
        let (s, mut clock) = store();
        apply(&s, &[set("A", "title", json!("Call dad"), 20, "P")], &mut clock).unwrap();
        assert_eq!(title(&s, "A"), None, "nothing to change yet");
        apply(&s, &[task("A", "Call mom", 10)], &mut clock).unwrap();
        assert_eq!(title(&s, "A"), Some(json!("Call dad")), "the waiting change applies once its item arrives");
    }

    #[test]
    fn move_into_deleted_project_drops_the_project() {
        let (s, mut clock) = store();
        let mut project = task("P", "Kitchen", 10);
        project.fields.insert("kind".into(), json!(1));
        apply(&s, &[project, task("X", "Buy tiles", 11)], &mut clock).unwrap();
        apply(&s, &[set("X", "start", json!(1), 12, "R"), change("P", Kind::Task, Op::Delete, json!({}), at(20, "R"))], &mut clock).unwrap();
        apply(&s, &[set("X", "project", json!("P"), 30, "Q")], &mut clock).unwrap();
        let fields = &values(&s)["X"];
        assert_eq!((fields["project"].clone(), fields["start"].clone()), (Value::Null, json!(1)), "out of the project, still in Anytime");
    }

    #[test]
    fn an_older_move_into_a_deleted_project_changes_nothing() {
        let (s, mut clock) = store();
        let mut q = task("Q", "Garden", 10);
        q.fields.insert("kind".into(), json!(1));
        let mut p = task("P", "Kitchen", 10);
        p.fields.insert("kind".into(), json!(1));
        apply(&s, &[q, p, task("X", "Buy tiles", 11), set("X", "project", json!("Q"), 30, "R"), set("X", "start", json!(1), 30, "R")], &mut clock).unwrap();
        apply(&s, &[change("P", Kind::Task, Op::Delete, json!({}), at(40, "R"))], &mut clock).unwrap();
        apply(&s, &[set("X", "project", json!("P"), 20, "Q")], &mut clock).unwrap();
        let fields = &values(&s)["X"];
        assert_eq!((fields["project"].clone(), fields["start"].clone()), (json!("Q"), json!(1)), "the newer move stands; no Inbox");
    }

    fn project(uid: &str, title: &str, ms: i64) -> Change {
        let mut project = task(uid, title, ms);
        project.fields.insert("kind".into(), json!(1));
        project
    }

    /// The list after `base`, then `one` and `two` in both orders: (one first, two first).
    fn both_orders(base: &[Change], one: &[Change], two: &[Change]) -> (List, List) {
        let run = |first: &[Change], second: &[Change]| {
            let (s, mut clock) = store();
            for changes in [base, first, second] {
                apply(&s, changes, &mut clock).unwrap();
            }
            values(&s)
        };
        (run(one, two), run(two, one))
    }

    #[test]
    fn a_move_out_of_a_deleted_project_is_the_same_in_any_order() {
        // One device moves X from P to Q; another, which already saw that, deletes P.
        let base = [project("P", "Kitchen", 10), project("Q", "Garden", 10), task("X", "Buy tiles", 11), set("X", "project", json!("P"), 12, "R"), set("X", "start", json!(1), 12, "R")];
        let moved = [set("X", "project", json!("Q"), 20, "A")];
        let deleted = [change("P", Kind::Task, Op::Delete, json!({}), at(30, "B"))];
        let (one, two) = both_orders(&base, &moved, &deleted);
        assert_eq!(one, two, "whichever arrives first");
        assert_eq!((one["X"]["project"].clone(), one["X"]["start"].clone()), (json!("Q"), json!(1)));
    }

    #[test]
    fn a_heading_moved_out_of_a_deleted_project_is_the_same_in_any_order() {
        let mut heading = task("H", "Buy", 11);
        heading.fields.insert("kind".into(), json!(2));
        heading.fields.insert("project".into(), json!("P"));
        let base = [project("P", "Kitchen", 10), project("Q", "Garden", 10), heading];
        let moved = [set("H", "project", json!("Q"), 20, "A")];
        let deleted = [change("P", Kind::Task, Op::Delete, json!({}), at(30, "B"))];
        let (one, two) = both_orders(&base, &moved, &deleted);
        assert_eq!(one, two, "whichever arrives first");
        assert_eq!(one.get("H").map(|h| h["project"].clone()), Some(json!("Q")), "the heading is kept, in Q");
    }

    #[test]
    fn heading_gone_keeps_the_project() {
        let (s, mut clock) = store();
        let mut project = task("P", "Kitchen", 10);
        project.fields.insert("kind".into(), json!(1));
        let mut heading = task("H", "Buy", 11);
        heading.fields.insert("kind".into(), json!(2));
        heading.fields.insert("project".into(), json!("P"));
        let mut todo = task("X", "Tiles", 12);
        todo.fields.insert("project".into(), json!("P"));
        todo.fields.insert("heading".into(), json!("H"));
        apply(&s, &[project, heading, todo, change("H", Kind::Task, Op::Delete, json!({}), at(20, "R"))], &mut clock).unwrap();
        let fields = &values(&s)["X"];
        assert_eq!((fields["project"].clone(), fields["heading"].clone()), (json!("P"), Value::Null));
    }

    #[test]
    fn checklist_item_of_a_deleted_todo_goes() {
        let (s, mut clock) = store();
        apply(&s, &[task("X", "Buy tiles", 10), change("X", Kind::Task, Op::Delete, json!({}), at(20, "R"))], &mut clock).unwrap();
        let item = change("C", Kind::Checklist, Op::Create, json!({"task": "X", "title": "Grout", "done": 0, "index": 10}), at(15, "P"));
        let moved = change("C2", Kind::Checklist, Op::Update, json!({"task": "X"}), at(25, "P"));
        apply(&s, &[item, moved], &mut clock).unwrap();
        assert!(s.all_checklist_items().unwrap().is_empty());
    }

    #[test]
    fn same_tag_on_two_devices_is_one() {
        let (s, mut clock) = store();
        let uid = crate::sync::ids::tag_uid("errands");
        let tag = |device: &str| change(&uid, Kind::Tag, Op::Create, json!({"title": "errands", "index": 10}), at(10, device));
        let link = |device: &str| change(&format!("X:{uid}"), Kind::Link, Op::Update, json!({"present": true}), at(12, device));
        apply(&s, &[task("X", "Buy tiles", 9), tag("R"), tag("P"), link("R"), link("P")], &mut clock).unwrap();
        assert_eq!(s.all_tags().unwrap().len(), 1);
        assert_eq!(s.task_tag_links().unwrap().len(), 1);
        apply(&s, &[change(&format!("X:{uid}"), Kind::Link, Op::Update, json!({"present": false}), at(20, "R"))], &mut clock).unwrap();
        assert!(s.task_tag_links().unwrap().is_empty(), "removed");
        apply(&s, &[change(&format!("X:{uid}"), Kind::Link, Op::Update, json!({"present": true}), at(30, "P"))], &mut clock).unwrap();
        assert_eq!(s.task_tag_links().unwrap().len(), 1, "and added back: links are never deleted for good");
    }

    #[test]
    fn tags_are_never_deleted() {
        let (s, mut clock) = store();
        let uid = crate::sync::ids::tag_uid("errands");
        apply(&s, &[change(&uid, Kind::Tag, Op::Create, json!({"title": "errands", "index": 10}), at(10, "R"))], &mut clock).unwrap();
        apply(&s, &[change(&uid, Kind::Tag, Op::Delete, json!({}), at(20, "R"))], &mut clock).unwrap();
        assert_eq!(s.all_tags().unwrap().len(), 1);
    }

    #[test]
    fn removed_tags_travel_in_checkpoints() {
        let uid = crate::sync::ids::tag_uid("calls");
        let tag = change(&uid, Kind::Tag, Op::Create, json!({"title": "calls", "index": 10}), at(9, "R"));
        let link = |present: bool, ms: i64| change(&format!("X:{uid}"), Kind::Link, Op::Update, json!({ "present": present }), at(ms, "R"));
        let (old, mut c1) = store();
        apply(&old, &[task("X", "Call", 5), tag.clone(), link(true, 10)], &mut c1).unwrap();
        let (new, mut c2) = store();
        apply(&new, &[task("X", "Call", 5), tag, link(true, 10), link(false, 20)], &mut c2).unwrap();
        let checkpoint = |s: &Store| crate::sync::format::Checkpoint {
            version: 1,
            history: "H".into(),
            device: "D".into(),
            covers: Default::default(),
            items: items(s).unwrap(),
            tombstones: Default::default(),
            pending: Vec::new(),
        };
        let (late, mut c3) = store();
        apply_checkpoint(&late, &checkpoint(&old), &mut c3).unwrap();
        apply_checkpoint(&late, &checkpoint(&new), &mut c3).unwrap();
        assert!(late.task_tag_links().unwrap().is_empty(), "the removal is in the newer checkpoint");
    }

    fn notes_after(s: &Store, uid: &str) -> Value {
        values(s).get(uid).and_then(|f| f.get("notes").cloned()).unwrap_or(Value::Null)
    }

    #[test]
    fn a_notes_change_applied_again_changes_nothing() {
        // Two processes, or a crash before "seen" was kept, can apply the same file twice.
        for (local_ms, theirs_ms) in [(300, 200), (150, 200)] {
            let (s, mut clock) = store();
            apply(&s, &[change("N", Kind::Task, Op::Create, json!({"title": "t", "notes": "base"}), at(100, "R"))], &mut clock).unwrap();
            let id = s.id_of("task", "N").unwrap().unwrap();
            s.conn().execute("UPDATE task SET notes = 'base\nmine' WHERE id = ?1", [id]).unwrap();
            set_stamp(s.conn(), "N", "notes", &at(local_ms, "Me")).unwrap();
            let mut theirs = set("N", "notes", json!("base\ntheirs"), theirs_ms, "R");
            theirs.base_notes = Some("base".into());
            apply(&s, std::slice::from_ref(&theirs), &mut clock).unwrap();
            let once = notes_after(&s, "N");
            assert!(once.as_str().unwrap().contains("mine") && once.as_str().unwrap().contains("theirs"), "{once}");
            apply(&s, &[theirs], &mut clock).unwrap();
            assert_eq!(notes_after(&s, "N"), once, "local {local_ms}, theirs {theirs_ms}");
        }
    }

    #[test]
    fn notes_merge_both_edits() {
        let (s, mut clock) = store();
        apply(&s, &[task("A", "Call mom", 10), set("A", "notes", json!("top\nbuy milk"), 20, "L")], &mut clock).unwrap();
        let mut theirs = set("A", "notes", json!("buy milk\nbottom"), 25, "R");
        theirs.base_notes = Some("buy milk".into());
        let applied = apply(&s, &[theirs], &mut clock).unwrap();
        assert_eq!(values(&s)["A"]["notes"], json!("top\nbuy milk\nbottom"));
        assert_eq!(applied.merged_notes, 1);
        let follow_up = s.outbox().unwrap();
        assert!(follow_up.iter().any(|r| r.field.as_deref() == Some("notes") && r.uid.as_deref() == Some("A")), "the merged text goes out");
    }

    #[test]
    fn concurrent_edits_converge() {
        // Two devices edit the same to-do offline: title on one, when and notes on both.
        let base = [task("A", "Call mom", 10), set("A", "notes", json!("buy milk"), 11, "R")];
        let mut phone_notes = set("A", "notes", json!("call first\nbuy milk"), 20, "Phone");
        phone_notes.base_notes = Some("buy milk".into());
        let mut laptop_notes = set("A", "notes", json!("buy milk\nand bread"), 21, "Laptop");
        laptop_notes.base_notes = Some("buy milk".into());
        let phone = [set("A", "title", json!("Call dad"), 20, "Phone"), phone_notes];
        let laptop = [set("A", "start", json!(1), 21, "Laptop"), laptop_notes];
        let (p, mut pc) = store();
        let (l, mut lc) = store();
        apply(&p, &base, &mut pc).unwrap();
        apply(&l, &base, &mut lc).unwrap();
        apply(&p, &phone, &mut pc).unwrap();
        apply(&l, &laptop, &mut lc).unwrap();
        apply(&p, &laptop, &mut pc).unwrap();
        apply(&l, &phone, &mut lc).unwrap();
        let (pv, lv) = (values(&p), values(&l));
        assert_eq!(pv["A"]["title"], json!("Call dad"));
        assert_eq!(pv["A"]["start"], json!(1));
        assert_eq!(pv["A"]["notes"], json!("call first\nbuy milk\nand bread"), "both edits kept");
        assert_eq!(pv, lv, "the same list on both");
    }
}
