//! SQLite persistence. Holds data only; which list a task belongs to is decided by `domain::rules`.

mod schema;

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::domain::area::Area;
use chrono::{NaiveDateTime, NaiveTime};

use crate::domain::day::{self, Day};
use crate::domain::repeat::{self, RepeatMode, Rule};
use crate::domain::tag::{ChecklistItem, Tag};
use crate::domain::task::{Kind, Start, Status, Task};
use crate::domain::when::{promotion_order, Placement};

pub struct Store {
    conn: Connection,
}

/// Every user table's rows at one moment; `Store::restore` puts them back (undo/redo).
#[derive(Debug, Clone)]
pub struct Snapshot {
    tables: Vec<(&'static str, Vec<Vec<rusqlite::types::Value>>)>,
}

/// The `setting` key recording the day the deadline notice went out (kept across undo).
pub const NOTICE_SENT_KEY: &str = "deadline_notified_on";

/// Tables a snapshot covers (everything the user can change).
const SNAPSHOT_TABLES: [&str; 6] = ["task", "area", "tag", "task_tag", "checklist_item", "setting"];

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
    pub evening: bool,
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
const INDEX_STEP: i64 = 10;

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path).with_context(|| format!("cannot open database {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Store::init(conn)
    }

    pub fn in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "foreign_keys", true)?;
        schema::migrate(&mut conn)?;
        Ok(Store { conn })
    }

    /// Rows changed through this connection since it opened; compare before/after an action to see
    /// whether it wrote anything.
    pub fn total_changes(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT total_changes()", [], |row| row.get(0))?)
    }

    /// Changes whenever another connection (the quick-entry window, `omagtd add`, the reminder
    /// timer) commits a change; this connection's own writes leave it alone.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.conn.pragma_query_value(None, "data_version", |row| row.get(0))?)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut tables = Vec::new();
        for table in SNAPSHOT_TABLES {
            let mut stmt = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
            let columns = stmt.column_count();
            let rows = stmt
                .query_map([], |row| (0..columns).map(|i| row.get::<_, rusqlite::types::Value>(i)).collect())?
                .collect::<rusqlite::Result<Vec<Vec<_>>>>()?;
            tables.push((table, rows));
        }
        Ok(Snapshot { tables })
    }

    /// Replaces all user data with a snapshot (ids are not reused afterwards). Which reminders were
    /// already sent is kept: a notification can't be taken back, so undo must not send it again.
    pub fn restore(&self, snapshot: &Snapshot) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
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
        for (id, day) in sent {
            tx.execute("UPDATE task SET reminded_on = ?2 WHERE id = ?1", params![id, day])?;
        }
        if let Some(day) = notice_sent {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![NOTICE_SENT_KEY, day],
            )?;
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
        let tx = self.conn.unchecked_transaction()?;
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
    }

    /// Whether the database holds no to-dos, areas or tags yet.
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM task) AND NOT EXISTS(SELECT 1 FROM area) AND NOT EXISTS(SELECT 1 FROM tag)",
            [],
            |row| row.get(0),
        )?)
    }

    /// Inserts exported rows in one transaction; columns this schema doesn't have are skipped.
    pub fn insert_tables_json(&self, tables: &serde_json::Map<String, serde_json::Value>) -> Result<()> {
        use rusqlite::types::Value as Sql;
        use serde_json::Value;
        let tx = self.conn.unchecked_transaction()?;
        for table in SNAPSHOT_TABLES {
            let Some(rows) = tables.get(table).and_then(Value::as_array) else { continue };
            let known: Vec<String> = tx
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for row in rows {
                let object = row.as_object().with_context(|| format!("a {table} row is not an object"))?;
                let mut columns = Vec::new();
                let mut values = Vec::new();
                for (name, value) in object.iter().filter(|(name, _)| known.contains(name)) {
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
                let placeholders = vec!["?"; columns.len()].join(", ");
                tx.execute(
                    &format!("INSERT INTO {table} ({}) VALUES ({placeholders})", columns.join(", ")),
                    rusqlite::params_from_iter(values),
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Writes a consistent copy of the whole database to `path` (which must not exist).
    pub fn vacuum_into(&self, path: &Path) -> Result<()> {
        self.conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        schema::version(&self.conn)
    }

    pub fn all_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, notes, status, start, start_date, evening, idx, today_idx,
                    stop_time, trashed, created, modified, kind, project_id, area_id, heading_id,
                    deadline, deadline_suppressed, repeat_rule, repeat_template_id, reminder, reminded_on
             FROM task ORDER BY id",
        )?;
        let tasks = stmt.query_map([], task_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(tasks)
    }

    pub fn insert(&self, new: NewTask) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO task (title, start, start_date, evening, idx, today_idx, created, modified,
                               kind, project_id, area_id, heading_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10, ?11)",
            params![
                new.title,
                new.start.code(),
                new.start_date.map(day::to_text),
                new.evening,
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
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE task SET start = ?2, start_date = ?3, evening = ?4, modified = ?5,
                             reminder = CASE WHEN ?3 IS NULL THEN NULL ELSE reminder END
             WHERE id = ?1",
            params![
                id,
                placement.start.code(),
                placement.start_date.map(day::to_text),
                placement.evening,
                now
            ],
        )?;
        if placement.to_today_top {
            let top = self.today_top(&tx)?;
            tx.execute("UPDATE task SET today_idx = ?2 WHERE id = ?1", params![id, top - 1])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_trashed(&self, id: i64, trashed: bool, now: i64) -> Result<()> {
        self.exec("UPDATE task SET trashed = ?2, modified = ?3 WHERE id = ?1", params![id, trashed, now])
    }

    /// Deletes trashed tasks for good, including the contents of trashed projects.
    pub fn empty_trash(&self) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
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
        let tx = self.conn.unchecked_transaction()?;
        let stop = (status != Status::Open).then_some(now);
        tx.execute(
            "UPDATE task SET status = ?2, stop_time = ?3, modified = ?4 WHERE id = ?1",
            params![id, status.code(), stop, now],
        )?;
        let mut changed = 0;
        if status != Status::Open {
            changed = tx.execute(
                "UPDATE task SET status = ?2, stop_time = ?3, modified = ?3
                 WHERE project_id = ?1 AND kind = 0 AND status = 0 AND repeat_rule IS NULL",
                params![id, status.code(), now],
            )?;
            tx.execute(
                "UPDATE task SET status = ?2, stop_time = ?3, modified = ?3
                 WHERE project_id = ?1 AND kind = 2 AND status = 0",
                params![id, status.code(), now],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    /// Puts a task in exactly one container. Leaving the Inbox for a container makes it Anytime.
    pub fn move_task(&self, id: i64, destination: Destination, now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let leave_inbox = "UPDATE task SET start = 1 WHERE id = ?1 AND start = 0";
        match destination {
            Destination::Inbox => {
                tx.execute(
                    "UPDATE task SET project_id = NULL, area_id = NULL, heading_id = NULL,
                            start = 0, start_date = NULL, evening = 0, reminder = NULL, modified = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
            }
            Destination::Area(area) => {
                tx.execute(
                    "UPDATE task SET project_id = NULL, heading_id = NULL, area_id = ?2, modified = ?3 WHERE id = ?1",
                    params![id, area, now],
                )?;
                tx.execute(leave_inbox, [id])?;
            }
            Destination::Project(project) => {
                tx.execute(
                    "UPDATE task SET project_id = ?2, heading_id = NULL, area_id = NULL, modified = ?3 WHERE id = ?1",
                    params![id, project, now],
                )?;
                tx.execute(leave_inbox, [id])?;
            }
            Destination::Heading(heading) => {
                tx.execute(
                    "UPDATE task SET heading_id = ?2, area_id = NULL,
                            project_id = (SELECT project_id FROM task WHERE id = ?2), modified = ?3
                     WHERE id = ?1",
                    params![id, heading, now],
                )?;
                tx.execute(leave_inbox, [id])?;
            }
            Destination::NoArea => {
                tx.execute("UPDATE task SET area_id = NULL, modified = ?2 WHERE id = ?1", params![id, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes a heading; its to-dos stay in the project, outside any heading.
    pub fn delete_heading(&self, id: i64, now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE task SET heading_id = NULL, modified = ?2 WHERE heading_id = ?1", params![id, now])?;
        tx.execute("DELETE FROM task WHERE id = ?1 AND kind = 2", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn all_tags(&self) -> Result<Vec<Tag>> {
        let mut stmt = self.conn.prepare("SELECT id, title, idx FROM tag ORDER BY idx, id")?;
        let tags = stmt
            .query_map([], |row| Ok(Tag { id: row.get(0)?, title: row.get(1)?, index: row.get(2)? }))?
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
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM task_tag WHERE task_id = ?1", [task])?;
        for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            tx.execute(
                "INSERT OR IGNORE INTO tag (title, idx) VALUES (?1, (SELECT COALESCE(MAX(idx), 0) + ?2 FROM tag))",
                params![name, INDEX_STEP],
            )?;
            let tag: i64 = tx.query_row("SELECT id FROM tag WHERE title = ?1", [name], |row| row.get(0))?;
            tx.execute("INSERT OR IGNORE INTO task_tag (task_id, tag_id) VALUES (?1, ?2)", params![task, tag])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn all_checklist_items(&self) -> Result<Vec<ChecklistItem>> {
        let mut stmt =
            self.conn.prepare("SELECT id, task_id, title, done, idx FROM checklist_item ORDER BY task_id, idx, id")?;
        let items = stmt
            .query_map([], |row| {
                Ok(ChecklistItem {
                    id: row.get(0)?,
                    task_id: row.get(1)?,
                    title: row.get(2)?,
                    done: row.get(3)?,
                    index: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Appends an item to a task's checklist.
    pub fn add_checklist_item(&self, task: i64, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO checklist_item (task_id, title, idx)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(idx), 0) + ?3 FROM checklist_item WHERE task_id = ?1))",
            params![task, title, INDEX_STEP],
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
        let tx = self.conn.unchecked_transaction()?;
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

    fn task(&self, id: i64) -> Result<Task> {
        self.all_tasks()?.into_iter().find(|t| t.id == id).with_context(|| format!("no task {id}"))
    }

    /// Makes a task repeat (creating or updating its hidden template) or, with `None`, stops it.
    /// The task itself stays as the current instance.
    pub fn set_repeat(&self, id: i64, rule: Option<&Rule>, today: Day, now: i64) -> Result<()> {
        let task = self.task(id)?;
        let template = if task.is_template() { Some(id) } else { task.repeat_template };
        let Some(rule) = rule else {
            if let Some(template) = template {
                let tx = self.conn.unchecked_transaction()?;
                tx.execute("UPDATE task SET repeat_template_id = NULL WHERE repeat_template_id = ?1", [template])?;
                tx.execute("DELETE FROM task WHERE id = ?1", [template])?;
                tx.execute("DELETE FROM task_tag WHERE task_id = ?1", [template])?;
                tx.execute("DELETE FROM checklist_item WHERE task_id = ?1", [template])?;
                tx.commit()?;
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
                let tx = self.conn.unchecked_transaction()?;
                tx.execute(
                    "INSERT INTO task (title, notes, kind, start, start_date, evening, project_id, area_id, heading_id,
                                       idx, reminder, repeat_rule, created, modified)
                     SELECT title, notes, 0, 2, ?2, evening, project_id, area_id, heading_id, idx, reminder, ?3, ?4, ?4
                     FROM task WHERE id = ?1",
                    params![id, next_text, text, now],
                )?;
                let template = tx.last_insert_rowid();
                copy_extras(&tx, id, template)?;
                tx.execute("UPDATE task SET repeat_template_id = ?2 WHERE id = ?1", params![id, template])?;
                tx.commit()?;
                Ok(())
            }
        }
    }

    /// Creates the due instance of every fixed-schedule template whose next date has come (one per
    /// template; missed occurrences are skipped) and advances the templates. Returns how many were made.
    pub fn run_repeats(&self, today: Day, now: i64) -> Result<usize> {
        // IMMEDIATE takes the write lock before reading, so the app and the reminder timer can't
        // both decide an instance is missing and create it twice.
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match self.run_repeats_locked(today, now) {
            Ok(created) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(created)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    fn run_repeats_locked(&self, today: Day, now: i64) -> Result<usize> {
        let mut created = 0;
        let tasks = self.all_tasks()?;
        // Repeats inside a trashed or closed project pause until the project is active again.
        let paused = |t: &Task| {
            t.project
                .and_then(|p| tasks.iter().find(|q| q.id == p))
                .is_some_and(|p| p.trashed || p.status != Status::Open)
        };
        for template in tasks.iter().filter(|t| t.is_template() && !t.trashed && !paused(t)) {
            let Some(rule) = template.repeat_rule.as_deref().and_then(|r| repeat::parse_rule(r).ok().flatten()) else {
                continue;
            };
            let Some(mut occurrence) = template.start_date.filter(|d| *d <= today) else { continue };
            if rule.mode != RepeatMode::Schedule {
                continue;
            }
            let mut next = repeat::next_after(&rule, occurrence);
            while next <= today {
                occurrence = next;
                next = repeat::next_after(&rule, next);
            }
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM task WHERE repeat_template_id = ?1 AND start_date = ?2 AND trashed = 0)",
                params![template.id, day::to_text(occurrence)],
                |row| row.get(0),
            )?;
            if !exists {
                insert_instance(&self.conn, template.id, occurrence, now)?;
                created += 1;
            }
            self.exec("UPDATE task SET start_date = ?2 WHERE id = ?1", params![template.id, day::to_text(next)])?;
        }
        Ok(created)
    }

    /// After an instance of an after-completion template is done, schedules the next one (unless an
    /// open instance already exists). Returns the new instance.
    pub fn on_completed(&self, id: i64, today: Day, now: i64) -> Result<Option<i64>> {
        let Some(template) = self.task(id)?.repeat_template else { return Ok(None) };
        let template = self.task(template)?;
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
        Ok(Some(self.create_instance(template.id, repeat::next_after(&rule, today), now)?))
    }

    fn create_instance(&self, template: i64, date: Day, now: i64) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        let instance = insert_instance(&tx, template, date, now)?;
        tx.commit()?;
        Ok(instance)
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
        Ok(self
            .all_tasks()?
            .into_iter()
            .filter(|t| {
                t.status == Status::Open
                    && !t.trashed
                    && !t.is_template()
                    && t.start_date == Some(today)
                    && t.reminder.is_some_and(|r| r <= now.time())
                    && t.reminded_on != Some(today)
            })
            .collect())
    }

    pub fn mark_reminded(&self, id: i64, today: Day) -> Result<()> {
        self.exec("UPDATE task SET reminded_on = ?2 WHERE id = ?1", params![id, day::to_text(today)])
    }

    pub fn all_areas(&self) -> Result<Vec<Area>> {
        let mut stmt = self.conn.prepare("SELECT id, title, idx FROM area ORDER BY idx, id")?;
        let areas = stmt
            .query_map([], |row| Ok(Area { id: row.get(0)?, title: row.get(1)?, index: row.get(2)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(areas)
    }

    /// The tag named `title` (any case), created at the end of the tag list when missing.
    pub fn insert_tag(&self, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT OR IGNORE INTO tag (title, idx) VALUES (?1, (SELECT COALESCE(MAX(idx), 0) + ?2 FROM tag))",
            params![title, INDEX_STEP],
        )?;
        Ok(self.conn.query_row("SELECT id FROM tag WHERE title = ?1 COLLATE NOCASE", [title], |row| row.get(0))?)
    }

    pub fn insert_area(&self, title: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO area (title, idx) VALUES (?1, (SELECT COALESCE(MAX(idx), 0) + ?2 FROM area))",
            params![title, INDEX_STEP],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_area(&self, id: i64, title: &str) -> Result<()> {
        self.exec("UPDATE area SET title = ?2 WHERE id = ?1", params![id, title])
    }

    /// Removes an area; its projects and loose to-dos go to the Trash.
    pub fn delete_area(&self, id: i64, now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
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
        let tx = self.conn.unchecked_transaction()?;
        for (position, id) in ids_in_new_order.iter().enumerate() {
            tx.execute(sql, params![id, position as i64 * INDEX_STEP])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves scheduled tasks whose day has come into Today, on top, oldest date first.
    pub fn promote_due(&self, today: Day, now: i64) -> Result<usize> {
        let order = promotion_order(&self.all_tasks()?, today);
        if order.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let base = self.today_top(&tx)? - order.len() as i64;
        for (i, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE task SET start = ?2, today_idx = ?3, modified = ?4 WHERE id = ?1",
                params![id, Start::Anytime.code(), base + i as i64, now],
            )?;
        }
        tx.commit()?;
        Ok(order.len())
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
        evening: row.get(6)?,
        index: row.get(7)?,
        today_index: row.get(8)?,
        stop_time: row.get(9)?,
        trashed: row.get(10)?,
        created: row.get(11)?,
        modified: row.get(12)?,
        kind: Kind::from_code(row.get(13)?).unwrap_or(Kind::Todo),
        project: row.get(14)?,
        area: row.get(15)?,
        heading: row.get(16)?,
        deadline: row.get::<_, Option<String>>(17)?.as_deref().and_then(day::from_text),
        deadline_suppressed: row.get::<_, Option<String>>(18)?.as_deref().and_then(day::from_text),
        repeat_rule: row.get(19)?,
        repeat_template: row.get(20)?,
        reminder: row
            .get::<_, Option<String>>(21)?
            .and_then(|t| NaiveTime::parse_from_str(&t, "%H:%M").ok()),
        reminded_on: row.get::<_, Option<String>>(22)?.as_deref().and_then(day::from_text),
    })
}

/// Adds one instance of a repeat template, dated `date`, with the template's tags and checklist.
fn insert_instance(conn: &Connection, template: i64, date: Day, now: i64) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO task (title, notes, kind, start, start_date, evening, project_id, area_id, heading_id,
                           idx, reminder, repeat_template_id, created, modified)
         SELECT title, notes, 0, 2, ?2, evening, project_id, area_id, heading_id, idx, reminder, id, ?3, ?3
         FROM task WHERE id = ?1",
        params![template, day::to_text(date), now],
    )?;
    let instance = conn.last_insert_rowid();
    copy_extras(conn, template, instance)?;
    Ok(instance)
}

/// Copies tags and checklist items (unchecked) from one task to another.
fn copy_extras(conn: &Connection, from: i64, to: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO task_tag (task_id, tag_id) SELECT ?2, tag_id FROM task_tag WHERE task_id = ?1",
        params![from, to],
    )?;
    conn.execute(
        "INSERT INTO checklist_item (task_id, title, done, idx) SELECT ?2, title, 0, idx FROM checklist_item WHERE task_id = ?1",
        params![from, to],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
