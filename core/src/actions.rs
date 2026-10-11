//! Changes a person makes to a to-do, as every omagtd makes them (the terminal and the phone).

use anyhow::Result;

use crate::domain::day::Day;
use crate::domain::task::{Kind, Status, Task};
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
