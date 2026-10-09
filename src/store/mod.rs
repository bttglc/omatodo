//! SQLite persistence. Holds data only; which list a task belongs to is decided by `domain::rules`.

mod schema;

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::domain::area::Area;
use crate::domain::day::{self, Day};
use crate::domain::task::{Kind, Start, Status, Task};
use crate::domain::when::{promotion_order, Placement};

pub struct Store {
    conn: Connection,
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

    pub fn schema_version(&self) -> Result<i64> {
        schema::version(&self.conn)
    }

    pub fn all_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, notes, status, start, start_date, evening, idx, today_idx,
                    stop_time, trashed, created, modified, kind, project_id, area_id, heading_id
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

    pub fn apply_placement(&self, id: i64, placement: &Placement, now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE task SET start = ?2, start_date = ?3, evening = ?4, modified = ?5 WHERE id = ?1",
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
                 WHERE project_id = ?1 AND kind = 0 AND status = 0",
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
                            start = 0, start_date = NULL, evening = 0, modified = ?2 WHERE id = ?1",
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

    pub fn all_areas(&self) -> Result<Vec<Area>> {
        let mut stmt = self.conn.prepare("SELECT id, title, idx FROM area ORDER BY idx, id")?;
        let areas = stmt
            .query_map([], |row| Ok(Area { id: row.get(0)?, title: row.get(1)?, index: row.get(2)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(areas)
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
    })
}

#[cfg(test)]
mod tests;
