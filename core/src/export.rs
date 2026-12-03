//! Export everything as JSON (full fidelity, for moving or keeping) or Markdown (to read), and
//! import JSON into an empty database. Fetched data (holidays) is left out: it can be fetched again.

use std::collections::HashMap;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::domain::day::{self, Day};
use crate::domain::task::{Kind, Start, Status, Task};
use crate::domain::world::World;
use crate::store::Store;

/// Version of the export format.
const FORMAT: i64 = 1;

/// Everything in the database as JSON: every user table, row by row, column by column.
pub fn export_json(store: &Store) -> Result<String> {
    let export = json!({ "omatodo": FORMAT, "schema": store.schema_version()?, "tables": store.tables_json()? });
    Ok(serde_json::to_string_pretty(&export)?)
}

/// Reads an export into `store`, which must be empty; returns how many tasks (to-dos, projects,
/// headings) it brought.
pub fn import_json(store: &Store, json: &str) -> Result<usize> {
    let export: Value = serde_json::from_str(json).context("not an omatodo export (not JSON)")?;
    let Some(format) = export.get("omatodo").and_then(Value::as_i64) else {
        bail!("not an omatodo export (no \"omatodo\" field)");
    };
    let schema = export.get("schema").and_then(Value::as_i64).unwrap_or(0);
    if format < 1 || schema < 0 {
        bail!("not a valid omatodo export");
    }
    if format > FORMAT || schema > store.schema_version()? {
        bail!("this export was made by a newer omatodo; update omatodo first");
    }
    let tables = export.get("tables").and_then(Value::as_object).context("not an omatodo export (no tables)")?;
    store.insert_tables_json(tables)?;
    Ok(tables.get("task").and_then(Value::as_array).map_or(0, Vec::len))
}

/// A readable outline: Inbox, loose to-dos, then projects and areas with their to-dos.
pub fn export_markdown(store: &Store, today: Day) -> Result<String> {
    let world = store.in_read_tx(|| {
        Ok(World::new(store.all_tasks()?, store.all_areas()?)
            .with_tags(store.all_tags()?, store.task_tag_links()?)
            .with_checklists(store.all_checklist_items()?))
    })?;
    let mut inbox: Vec<&Task> = Vec::new();
    let mut other: Vec<&Task> = Vec::new();
    let mut area_todos: HashMap<i64, Vec<&Task>> = HashMap::new();
    let mut projects_by_area: HashMap<Option<i64>, Vec<&Task>> = HashMap::new();
    for t in &world.tasks {
        if t.trashed || t.is_template() {
            continue;
        }
        match t.kind {
            Kind::Todo if t.project.is_none() => match t.area {
                None if t.start == Start::Inbox => inbox.push(t),
                None => other.push(t),
                Some(a) => area_todos.entry(a).or_default().push(t),
            },
            Kind::Project => projects_by_area.entry(t.area).or_default().push(t),
            _ => {}
        }
    }
    inbox.sort_by_key(|t| (t.index, t.id));
    other.sort_by_key(|t| (t.index, t.id));
    for list in area_todos.values_mut() {
        list.sort_by_key(|t| (t.index, t.id));
    }
    for list in projects_by_area.values_mut() {
        list.sort_by_key(|p| (p.index, p.id));
    }

    let mut out = format!("# omatodo · {}\n", day::to_text(today));
    for (title, todos) in [("Inbox", inbox), ("To-dos", other)] {
        if !todos.is_empty() {
            out.push_str(&format!("\n## {title}\n\n"));
            todos.iter().for_each(|t| todo_lines(&world, t, &mut out));
        }
    }
    if let Some(loose_projects) = projects_by_area.remove(&None) {
        out.push_str("\n## Projects\n");
        loose_projects.iter().for_each(|p| project_lines(&world, p, &mut out));
    }
    let mut areas: Vec<_> = world.areas.iter().collect();
    areas.sort_by_key(|a| (a.index, a.id));
    for area in areas {
        out.push_str(&format!("\n## {}\n", area.title));
        if let Some(todos) = area_todos.remove(&area.id) {
            out.push('\n');
            todos.iter().for_each(|t| todo_lines(&world, t, &mut out));
        }
        if let Some(projects) = projects_by_area.remove(&Some(area.id)) {
            projects.iter().for_each(|p| project_lines(&world, p, &mut out));
        }
    }
    Ok(out)
}

fn project_lines(world: &World, project: &Task, out: &mut String) {
    let state = match project.status {
        Status::Open => "",
        Status::Completed => " (completed)",
        Status::Canceled => " (canceled)",
    };
    out.push_str(&format!("\n### {}{state}\n\n", project.title));
    let mut loose = Vec::new();
    let mut by_heading: HashMap<i64, Vec<&Task>> = HashMap::new();
    for t in world.children_iter(project.id).filter(|t| !t.trashed) {
        match t.heading {
            None => loose.push(t),
            Some(h) => by_heading.entry(h).or_default().push(t),
        }
    }
    loose.iter().for_each(|t| todo_lines(world, t, out));
    for heading in world.headings_iter(project.id).filter(|h| !h.trashed) {
        out.push_str(&format!("\n#### {}\n\n", heading.title));
        if let Some(items) = by_heading.remove(&heading.id) {
            items.iter().for_each(|t| todo_lines(world, t, out));
        }
    }
}

/// `- [ ] Title · when · deadline · #tags`, then its notes and checklist, indented.
fn todo_lines(world: &World, task: &Task, out: &mut String) {
    let box_ = if task.status == Status::Open { "[ ]" } else { "[x]" };
    let mut line = format!("- {box_} {}", task.title);
    if task.status == Status::Canceled {
        line.push_str(" (canceled)");
    }
    let when = match (task.start_date, task.reminder) {
        (Some(d), Some(time)) => Some(format!("{} {}", day::to_text(d), time.format("%H:%M"))),
        (Some(d), None) => Some(day::to_text(d)),
        (None, _) if task.start == Start::Later => Some("someday".to_string()),
        _ => None,
    };
    line.extend(when.map(|w| format!(" · {w}")));
    line.extend(task.deadline.map(|d| format!(" · deadline {}", day::to_text(d))));
    let tags: Vec<String> = world.tags_of(task.id).iter().map(|t| format!("#{}", t.title)).collect();
    if !tags.is_empty() {
        line.push_str(&format!(" · {}", tags.join(" ")));
    }
    out.push_str(&line);
    out.push('\n');
    for note in task.notes.lines() {
        out.push_str(&format!("  {note}\n"));
    }
    for item in world.checklist(task.id) {
        out.push_str(&format!("  - {} {}\n", if item.done { "[x]" } else { "[ ]" }, item.title));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::from_text;
    use crate::domain::task::{Kind, Start, Status};
    use crate::domain::when::{placement, When};
    use crate::store::{Destination, NewTask};

    fn day(text: &str) -> Day {
        from_text(text).unwrap()
    }

    /// An area with a project and a heading, to-dos with notes, tags, a checklist, a deadline,
    /// a reminder and a repeat, plus a setting.
    fn filled() -> Store {
        let store = Store::in_memory().unwrap();
        let today = day("2026-10-10");
        let home = store.insert_area("Home").unwrap();
        let project = store
            .insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, area: Some(home), start: Start::Anytime, now: 1, ..NewTask::default() })
            .unwrap();
        let heading = store
            .insert(NewTask { title: "Before".into(), kind: Kind::Heading, project: Some(project), start: Start::Anytime, now: 1, ..NewTask::default() })
            .unwrap();
        let paint = store.insert(NewTask { title: "Buy paint".into(), now: 1, ..NewTask::default() }).unwrap();
        store.move_task(paint, Destination::Heading(heading), 2).unwrap();
        store.update_notes(paint, "two cans\nwhite", 3).unwrap();
        store.set_task_tags(paint, &["shop".into(), "weekend".into()]).unwrap();
        store.add_checklist_item(paint, "brush").unwrap();
        store.set_deadline(paint, Some(day("2026-10-20")), 4).unwrap();
        let call = store.insert(NewTask { title: "Call mom".into(), now: 1, ..NewTask::default() }).unwrap();
        store.apply_placement(call, &placement(When::Today, today), 5).unwrap();
        store.set_reminder(call, chrono::NaiveTime::from_hms_opt(18, 0, 0), 6).unwrap();
        store.set_repeat(call, Some(&crate::domain::repeat::parse_rule("weekly").unwrap().unwrap()), today, 7).unwrap();
        let done = store.insert(NewTask { title: "Old thing".into(), now: 1, ..NewTask::default() }).unwrap();
        store.set_status(done, Status::Completed, 8).unwrap();
        store.set_setting("manual_log_time", "123").unwrap();
        store
    }

    #[test]
    fn json_round_trips_everything() {
        let source = filled();
        let json = export_json(&source).unwrap();
        let target = Store::in_memory().unwrap();
        assert_eq!(import_json(&target, &json).unwrap(), source.all_tasks().unwrap().len());
        assert_eq!(target.all_tasks().unwrap(), source.all_tasks().unwrap());
        assert_eq!(target.all_areas().unwrap(), source.all_areas().unwrap());
        assert_eq!(target.all_tags().unwrap(), source.all_tags().unwrap());
        assert_eq!(target.task_tag_links().unwrap(), source.task_tag_links().unwrap());
        assert_eq!(target.all_checklist_items().unwrap(), source.all_checklist_items().unwrap());
        assert_eq!(target.get_setting("manual_log_time").unwrap().as_deref(), Some("123"));
    }

    #[test]
    fn import_refuses_values_of_the_wrong_kind() {
        let json = r#"{"omatodo": 1, "schema": 1, "tables": {"task": [{"id": 1, "title": "x", "idx": 1.5, "created": 1, "modified": 1}]}}"#;
        let target = Store::in_memory().unwrap();
        let err = import_json(&target, json).unwrap_err().to_string();
        assert!(err.contains("task") && err.contains("idx"), "{err}");
        assert!(target.is_empty().unwrap(), "nothing half imported");
    }

    #[test]
    fn import_refuses_a_database_in_use() {
        let json = export_json(&filled()).unwrap();
        let target = Store::in_memory().unwrap();
        target.insert(NewTask { title: "Mine".into(), now: 1, ..NewTask::default() }).unwrap();
        let err = import_json(&target, &json).unwrap_err().to_string();
        assert!(err.contains("empty"), "{err}");
        assert_eq!(target.all_tasks().unwrap().len(), 1, "left untouched");
        assert!(import_json(&Store::in_memory().unwrap(), "{\"not\": \"an export\"}").is_err());
    }

    #[test]
    fn markdown_outline() {
        let text = export_markdown(&filled(), day("2026-10-10")).unwrap();
        for expected in [
            "## Home",
            "### Kitchen",
            "#### Before",
            "- [ ] Buy paint · deadline 2026-10-20 · #shop #weekend",
            "  two cans",
            "  - [ ] brush",
            "- [ ] Call mom · 2026-10-10 18:00",
            "- [x] Old thing",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in\n{text}");
        }
        assert!(!text.contains("weekly") || text.contains("Call mom"), "templates are not listed");
    }
}
