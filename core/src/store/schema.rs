//! Schema migrations, applied in order and tracked with `PRAGMA user_version`. Append only.

use anyhow::{bail, Result};
use rusqlite::{Connection, TransactionBehavior};

pub(super) const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE task (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        title      TEXT    NOT NULL DEFAULT '',
        notes      TEXT    NOT NULL DEFAULT '',
        status     INTEGER NOT NULL DEFAULT 0,
        start      INTEGER NOT NULL DEFAULT 0,
        start_date TEXT,
        evening    INTEGER NOT NULL DEFAULT 0,
        idx        INTEGER NOT NULL DEFAULT 0,
        today_idx  INTEGER NOT NULL DEFAULT 0,
        stop_time  INTEGER,
        trashed    INTEGER NOT NULL DEFAULT 0,
        created    INTEGER NOT NULL,
        modified   INTEGER NOT NULL
    );
    CREATE TABLE setting (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );",
    // v2: areas, projects, headings
    "ALTER TABLE task ADD COLUMN kind INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE task ADD COLUMN project_id INTEGER;
    ALTER TABLE task ADD COLUMN area_id INTEGER;
    ALTER TABLE task ADD COLUMN heading_id INTEGER;
    CREATE INDEX task_project ON task(project_id);
    CREATE INDEX task_area ON task(area_id);
    CREATE TABLE area (
        id    INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT    NOT NULL DEFAULT '',
        idx   INTEGER NOT NULL DEFAULT 0
    );",
    // v3: tags, checklists, deadlines
    "ALTER TABLE task ADD COLUMN deadline TEXT;
    ALTER TABLE task ADD COLUMN deadline_suppressed TEXT;
    CREATE TABLE tag (
        id    INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT    NOT NULL UNIQUE COLLATE NOCASE,
        idx   INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE task_tag (
        task_id INTEGER NOT NULL,
        tag_id  INTEGER NOT NULL,
        PRIMARY KEY (task_id, tag_id)
    );
    CREATE TABLE checklist_item (
        id      INTEGER PRIMARY KEY AUTOINCREMENT,
        task_id INTEGER NOT NULL,
        title   TEXT    NOT NULL DEFAULT '',
        done    INTEGER NOT NULL DEFAULT 0,
        idx     INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX checklist_task ON checklist_item(task_id);",
    // v4: repeating to-dos and reminders
    "ALTER TABLE task ADD COLUMN repeat_rule TEXT;
    ALTER TABLE task ADD COLUMN repeat_template_id INTEGER;
    ALTER TABLE task ADD COLUMN reminder TEXT;
    ALTER TABLE task ADD COLUMN reminded_on TEXT;
    CREATE INDEX task_template ON task(repeat_template_id);",
    // v5: public holidays fetched on request (not user data: undo never touches them)
    "CREATE TABLE holiday (
        country TEXT NOT NULL,
        day     TEXT NOT NULL,
        name    TEXT NOT NULL,
        PRIMARY KEY (country, day, name)
    );
    CREATE TABLE holiday_year (
        country TEXT    NOT NULL,
        year    INTEGER NOT NULL,
        PRIMARY KEY (country, year)
    );",
    // v6: no This Evening; its to-dos are plain Today to-dos (the column stays, unused)
    "UPDATE task SET evening = 0;",
    // v7: sync — global ids (filled in by `Store::init`), field stamps, tombstones, the outbox of
    // changes to send, changes waiting for something they refer to, and sync settings
    "ALTER TABLE task ADD COLUMN uid TEXT;
    ALTER TABLE area ADD COLUMN uid TEXT;
    ALTER TABLE tag ADD COLUMN uid TEXT;
    ALTER TABLE checklist_item ADD COLUMN uid TEXT;
    CREATE TABLE field_stamp (
        uid   TEXT NOT NULL,
        field TEXT NOT NULL,
        stamp TEXT NOT NULL,
        PRIMARY KEY (uid, field)
    );
    CREATE TABLE tombstone (
        uid   TEXT PRIMARY KEY,
        stamp TEXT NOT NULL
    );
    CREATE TABLE outbox (
        seq     INTEGER PRIMARY KEY AUTOINCREMENT,
        entity  TEXT NOT NULL,
        row_id  INTEGER,
        uid     TEXT,
        field   TEXT,
        op      TEXT NOT NULL,
        old     TEXT,
        derived INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE pending (
        seq  INTEGER PRIMARY KEY AUTOINCREMENT,
        uid  TEXT NOT NULL,
        line TEXT NOT NULL
    );
    CREATE TABLE sync_state (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE batch (
        number INTEGER PRIMARY KEY,
        body   BLOB NOT NULL
    );",
    // v8: indexes for headings, reverse tag lookups, and pending sync rows
    "CREATE INDEX IF NOT EXISTS task_heading ON task(heading_id);
    CREATE INDEX IF NOT EXISTS task_tag_tag ON task_tag(tag_id);
    CREATE INDEX IF NOT EXISTS pending_uid ON pending(uid);",
];

pub const LATEST: i64 = MIGRATIONS.len() as i64;

pub fn version(conn: &Connection) -> Result<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    if version(conn)? == LATEST {
        return Ok(());
    }
    // Take the write lock before reading the version again: after an update the app and the
    // reminder timer may open the old database at the same moment, and only one may upgrade it.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = version(&tx)?;
    if current < 0 {
        bail!("database schema version ({current}) is invalid or corrupt");
    }
    if current > LATEST {
        bail!("database was created by a newer omatodo (schema {current}, this build knows {LATEST})");
    }
    let start = usize::try_from(current).unwrap_or(MIGRATIONS.len());
    for sql in MIGRATIONS.iter().skip(start) {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", LATEST)?;
    tx.commit()?;
    Ok(())
}
