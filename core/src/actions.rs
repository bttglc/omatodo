//! Changes a person makes to a to-do, as every omatodo makes them (the terminal and the phone).

use std::collections::HashSet;

use anyhow::Result;

use crate::domain::day::Day;
use crate::domain::rules::{deadline_due, is_today, Ctx};
use crate::domain::task::{Kind, Start, Status, Task};
use crate::domain::title::Schedule;
use crate::domain::when::{placement, When};
use crate::domain::world::World;
use crate::store::Store;

/// Completes, cancels or reopens a to-do or project. A repeat's copy that is done makes the next
/// one. Closing a project closes its open to-dos too, so it is asked about first: unless
/// `confirmed`, the question comes back and nothing changes.
pub fn set_status(store: &Store, world: &World, task: &Task, status: Status, today: Day, now: i64, confirmed: bool) -> Result<Option<String>> {
    if task.kind == Kind::Project && status != Status::Open {
        let open = world.children(task.id).iter().filter(|t| t.status == Status::Open && !t.trashed).count();
        if open > 0 && !confirmed {
            let verb = if status == Status::Completed { "Complete" } else { "Cancel" };
            return Ok(Some(format!("{verb} \"{}\" and its {open} open to-do{}?", task.title, if open == 1 { "" } else { "s" })));
        }
        store.set_status_with_children(task.id, status, now)?;
        return Ok(None);
    }
    store.set_status(task.id, status, now)?;
    if status != Status::Open && task.repeat_template.is_some() {
        store.on_completed(task.id, today, now)?;
    }
    Ok(None)
}

fn unique_tasks<'a>(world: &'a World, ids: &[i64]) -> Vec<&'a Task> {
    let mut seen = HashSet::with_capacity(ids.len());
    ids.iter().filter(|id| seen.insert(**id)).filter_map(|id| world.task(*id)).collect()
}

/// Completes (or cancels) several to-dos at once, projects with their contents and without asking;
/// when all already have that status, reopens them instead. Headings and repeat templates stay.
pub fn set_status_all(store: &Store, world: &World, ids: &[i64], target: Status, today: Day, now: i64) -> Result<()> {
    let tasks: Vec<&Task> = unique_tasks(world, ids)
        .into_iter()
        .filter(|t| t.kind != Kind::Heading && !t.is_template())
        .collect();
    if tasks.is_empty() {
        return Ok(());
    }
    let next = if tasks.iter().all(|t| t.status == target) { Status::Open } else { target };
    store.in_write_tx(|| {
        for task in tasks {
            set_status(store, world, task, next, today, now, true)?;
        }
        Ok(())
    })
}

/// What a selection's action leaves alone: headings take no When, tags or deadline, a repeat's own
/// row takes only title, notes and rule edits, and a trashed to-do is put back first.
fn takes_when(task: &Task) -> bool {
    task.kind != Kind::Heading && !task.is_template() && !task.trashed
}

/// Moves a selection to the Trash: a repeat's own row stops repeating instead (its copies stay), a
/// heading goes and its to-dos stay in the project.
pub fn trash_all(store: &Store, world: &World, ids: &[i64], today: Day, now: i64) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| !t.trashed) {
            if task.is_template() {
                store.set_repeat(task.id, None, today, now)?;
            } else if task.kind == Kind::Heading {
                store.delete_heading(task.id, now)?;
            } else {
                store.set_trashed(task.id, true, now)?;
            }
        }
        Ok(())
    })
}

/// Takes a selection out of the Trash.
pub fn put_back_all(store: &Store, world: &World, ids: &[i64], now: i64) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| t.trashed) {
            store.set_trashed(task.id, false, now)?;
        }
        Ok(())
    })
}

/// When for a selection (see `takes_when` for what it leaves alone).
pub fn when_all(store: &Store, world: &World, ctx: &Ctx, ids: &[i64], when: When, now: i64) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| takes_when(t)) {
            apply_when(store, world, ctx, task.id, when, now)?;
        }
        Ok(())
    })
}

/// A typed schedule ("fri 9am", "every monday") for a selection.
pub fn schedule_all(store: &Store, world: &World, ctx: &Ctx, ids: &[i64], schedule: &Schedule, now: i64) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| takes_when(t)) {
            apply_schedule(store, world, ctx, task.id, schedule, now)?;
        }
        Ok(())
    })
}

/// A deadline (or none) for a selection; headings and repeats' own rows have none.
pub fn deadline_all(store: &Store, world: &World, ids: &[i64], day: Option<Day>, now: i64) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| t.kind != Kind::Heading && !t.is_template()) {
            store.set_deadline(task.id, day, now)?;
        }
        Ok(())
    })
}

/// Exactly these tags for a selection; headings and repeats' own rows have none.
pub fn tags_all(store: &Store, world: &World, ids: &[i64], tags: &[String]) -> Result<()> {
    store.in_write_tx(|| {
        for task in unique_tasks(world, ids).into_iter().filter(|t| t.kind != Kind::Heading && !t.is_template()) {
            store.set_task_tags(task.id, tags)?;
        }
        Ok(())
    })
}

/// Puts a to-do in When's place: Today, a day, Anytime, Someday or the Inbox. Taking a to-do whose
/// deadline put it in Today out of Today keeps it out until the deadline changes; one already in
/// Today keeps its place there.
pub fn apply_when(store: &Store, world: &World, ctx: &Ctx, id: i64, when: When, now: i64) -> Result<()> {
    let mut place = placement(when, ctx.today);
    let lands_in_today = place.start == Start::Anytime && place.start_date.is_some_and(|d| d <= ctx.today);
    if let Some(task) = world.task(id)
        && deadline_due(task, ctx)
        && !lands_in_today
    {
        store.suppress_deadline(id, now)?;
    }
    if let Some(task) = world.task(id)
        && is_today(task, ctx)
        && place.start == Start::Anytime
        && place.start_date.is_some()
    {
        place.to_today_top = false;
    }
    store.apply_placement(id, &place, now)
}

/// Everything a schedule says: the When day, then reminder, deadline and repeat.
pub fn apply_schedule(store: &Store, world: &World, ctx: &Ctx, id: i64, schedule: &Schedule, now: i64) -> Result<()> {
    if let Some(when) = schedule.when {
        apply_when(store, world, ctx, id, when, now)?;
    }
    crate::capture::apply_schedule_extras(store, id, schedule, ctx.today, now)
}

/// A deadline typed like the computer's Deadline prompt: a day ("fri", "oct 20", "+3d", "today"),
/// or nothing / "none" to clear it.
pub fn deadline_day(text: &str, today: Day, order: crate::domain::parse::DateOrder) -> Result<Option<Day>, String> {
    let trimmed = text.trim().to_lowercase();
    if trimmed.is_empty() || trimmed == "none" {
        return Ok(None);
    }
    match crate::domain::parse::parse_when(text, today, order)? {
        When::Date(day) => Ok(Some(day)),
        When::Today => Ok(Some(today)),
        _ => Err("A deadline needs a date (e.g. fri, oct 20, +3d)".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::task::{Kind, Start};
    use crate::store::{NewTask, Store};
    use crate::view::load_world;

    #[test]
    fn a_project_with_open_todos_asks_first() {
        let store = Store::in_memory().unwrap();
        let project = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        store.insert(NewTask { title: "Tiles".into(), project: Some(project), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let world = load_world(&store).unwrap();
        let task = world.task(project).unwrap().clone();
        let today = crate::domain::day::from_text("2026-10-12").unwrap();
        assert_eq!(
            set_status(&store, &world, &task, Status::Completed, today, 10, false).unwrap(),
            Some("Complete \"Kitchen\" and its 1 open to-do?".to_string())
        );
        assert!(load_world(&store).unwrap().tasks.iter().all(|t| t.status == Status::Open), "nothing changed yet");
        assert_eq!(set_status(&store, &world, &task, Status::Completed, today, 10, true).unwrap(), None);
        assert!(load_world(&store).unwrap().tasks.iter().all(|t| t.status == Status::Completed), "with its to-dos");
    }

    #[test]
    fn several_complete_together_or_reopen_when_all_were() {
        let store = Store::in_memory().unwrap();
        let project = store.insert(NewTask { title: "Kitchen".into(), kind: Kind::Project, start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let tiles = store.insert(NewTask { title: "Tiles".into(), project: Some(project), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let call = store.insert(NewTask { title: "Call".into(), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        let today = crate::domain::day::from_text("2026-10-12").unwrap();
        let status = |id| load_world(&store).unwrap().task(id).unwrap().status;
        set_status_all(&store, &load_world(&store).unwrap(), &[project, call], Status::Completed, today, 10).unwrap();
        assert_eq!([status(project), status(tiles), status(call)], [Status::Completed; 3], "a project with its to-dos, no question");
        set_status_all(&store, &load_world(&store).unwrap(), &[call], Status::Completed, today, 11).unwrap();
        assert_eq!(status(call), Status::Open, "all were done: reopened");
    }

    #[test]
    fn apply_when_keeps_a_suppressed_deadline_out() {
        use crate::domain::rules::{list_tasks, Ctx};
        use crate::domain::task::ListId;
        let store = Store::in_memory().unwrap();
        let today = crate::domain::day::from_text("2026-10-12").unwrap();
        let id = store.insert(NewTask { title: "Pay rent".into(), start: Start::Anytime, now: 1, ..NewTask::default() }).unwrap();
        store.set_deadline(id, Some(today), 2).unwrap();
        let ctx = Ctx { today, now: 10, log_cutoff: i64::MIN };
        let world = load_world(&store).unwrap();
        assert_eq!(list_tasks(&world, ListId::Today, &ctx).len(), 1, "due today: in Today");
        apply_when(&store, &world, &ctx, id, When::Someday, 11).unwrap();
        let world = load_world(&store).unwrap();
        assert!(list_tasks(&world, ListId::Today, &ctx).is_empty(), "moved out, it stays out");
    }

    #[test]
    fn a_todo_completes_and_reopens() {
        let store = Store::in_memory().unwrap();
        let id = store.insert(NewTask { title: "Call mom".into(), now: 1, ..NewTask::default() }).unwrap();
        let world = load_world(&store).unwrap();
        let today = crate::domain::day::from_text("2026-10-12").unwrap();
        let task = world.task(id).unwrap().clone();
        assert_eq!(set_status(&store, &world, &task, Status::Completed, today, 10, false).unwrap(), None);
        assert_eq!(load_world(&store).unwrap().task(id).unwrap().status, Status::Completed);
        set_status(&store, &world, &task, Status::Open, today, 11, false).unwrap();
        assert_eq!(load_world(&store).unwrap().task(id).unwrap().status, Status::Open);
    }
}
