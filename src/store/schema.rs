//! Schema migrations, applied in order and tracked with `PRAGMA user_version`. Append only.

use anyhow::{bail, Result};
use rusqlite::Connection;

const MIGRATIONS: &[&str] = &[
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
];

pub const LATEST: i64 = MIGRATIONS.len() as i64;

pub fn version(conn: &Connection) -> Result<i64> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let current = version(conn)?;
    if current > LATEST {
        bail!("database was created by a newer omagtd (schema {current}, this build knows {LATEST})");
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
