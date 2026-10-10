//! Which list a task belongs to, and in what order, as written down in `docs/list-rules.md`;
//! nothing here reads the clock or the database.

use super::day::Day;
use super::task::{Kind, ListId, Start, Status, Task};
use super::world::World;

/// When completed items leave their list for the Logbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogbookMode {
    Immediately,
    #[default]
    Daily,
    Manual,
}

/// The moment-in-time inputs every rule needs.
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub today: Day,
    pub now: i64,
    pub log_cutoff: i64,
}

/// Completed items with a stop time at or before this instant are in the Logbook.
pub fn log_cutoff(mode: LogbookMode, now: i64, today_midnight: i64, manual_log_time: Option<i64>) -> i64 {
    match mode {
        LogbookMode::Immediately => now,
        LogbookMode::Daily => today_midnight,
        LogbookMode::Manual => manual_log_time.unwrap_or(i64::MIN),
    }
}

pub fn is_logged(task: &Task, ctx: &Ctx) -> bool {
    task.status != Status::Open && task.stop_time.is_some_and(|stop| stop <= ctx.log_cutoff)
}

/// Visible in the working lists: neither trashed nor logged.
pub fn is_live(task: &Task, ctx: &Ctx) -> bool {
    !task.trashed && !is_logged(task, ctx)
}

/// Today's date rule alone (start Anytime, dated today or earlier), including This Evening.
/// Containers are not considered; use `in_list` for list membership.
pub fn is_today(task: &Task, ctx: &Ctx) -> bool {
    is_live(task, ctx)
        && task.kind != Kind::Heading
        && task.start == Start::Anytime
        && task.start_date.is_some_and(|d| d <= ctx.today)
}

/// A deadline due today or earlier pulls an undated task into Today, unless the user removed it
/// from Today for that deadline (`docs/list-rules.md` §5).
pub fn deadline_due(task: &Task, ctx: &Ctx) -> bool {
    task.kind != Kind::Heading
        && task.start_date.is_none()
        && task.deadline.is_some_and(|d| d <= ctx.today)
        && task.deadline_suppressed != task.deadline
}

/// The day a task shows up in Upcoming: its start date, or for undated tasks its deadline.
pub fn upcoming_day(task: &Task) -> Option<Day> {
    task.start_date.or(task.deadline)
}

pub fn is_evening(task: &Task, ctx: &Ctx) -> bool {
    is_today(task, ctx) && task.evening
}

/// Where a project (or any task) sits by its own When, ignoring containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    Inbox,
    Anytime,
    Upcoming,
    Someday,
}

pub fn bucket(task: &Task, ctx: &Ctx) -> Bucket {
    match (task.start, task.start_date) {
        (Start::Inbox, _) => Bucket::Inbox,
        (Start::Anytime, _) => Bucket::Anytime,
        (Start::Later, None) => Bucket::Someday,
        (Start::Later, Some(d)) if d > ctx.today => Bucket::Upcoming,
        (Start::Later, Some(_)) => Bucket::Anytime,
    }
}

/// A task's project, if any, is neither logged nor trashed.
pub fn parent_active(task: &Task, world: &World, ctx: &Ctx) -> bool {
    world.project_of(task).is_none_or(|p| is_live(p, ctx))
}

fn visible(task: &Task, world: &World, ctx: &Ctx) -> bool {
    task.kind != Kind::Heading && !task.is_template() && is_live(task, ctx) && parent_active(task, world, ctx)
}

/// To-dos outside projects, or inside projects that are in the Anytime bucket.
fn in_anytime_container(task: &Task, world: &World, ctx: &Ctx) -> bool {
    world.project_of(task).is_none_or(|p| bucket(p, ctx) == Bucket::Anytime)
}

pub fn in_list(task: &Task, list: ListId, world: &World, ctx: &Ctx) -> bool {
    let todo = task.kind == Kind::Todo;
    let project = task.kind == Kind::Project;
    match list {
        ListId::Inbox => todo && visible(task, world, ctx) && task.start == Start::Inbox,
        ListId::Today => visible(task, world, ctx) && (is_today(task, ctx) || deadline_due(task, ctx)),
        ListId::Upcoming => {
            visible(task, world, ctx)
                && ((task.start == Start::Later && task.start_date.is_some_and(|d| d > ctx.today))
                    || (task.start_date.is_none() && task.deadline.is_some_and(|d| d > ctx.today)))
        }
        ListId::Anytime => {
            visible(task, world, ctx)
                && ((todo && task.start == Start::Anytime && in_anytime_container(task, world, ctx))
                    || (project && bucket(task, ctx) == Bucket::Anytime))
        }
        ListId::Someday => {
            visible(task, world, ctx)
                && ((todo
                    && task.start == Start::Later
                    && task.start_date.is_none()
                    && in_anytime_container(task, world, ctx))
                    || (project && bucket(task, ctx) == Bucket::Someday))
        }
        ListId::Logbook => {
            task.kind != Kind::Heading
                && !task.is_template()
                && !task.trashed
                && is_logged(task, ctx)
                && world.project_of(task).is_none_or(|p| !is_logged(p, ctx))
        }
        ListId::Trash => {
            task.kind != Kind::Heading
                && !task.is_template()
                && task.trashed
                && world.project_of(task).is_none_or(|p| !p.trashed)
        }
    }
}

/// Members of `list` in display order.
pub fn list_tasks(world: &World, list: ListId, ctx: &Ctx) -> Vec<Task> {
    let mut members: Vec<Task> = world.tasks.iter().filter(|t| in_list(t, list, world, ctx)).cloned().collect();
    match list {
        // Timed to-dos are appointments: they come first on their day, by time.
        ListId::Today => members.sort_by_key(|t| (t.evening, t.reminder.is_none(), t.reminder, t.today_index, t.id)),
        ListId::Upcoming => members.sort_by_key(|t| (upcoming_day(t), t.reminder.is_none(), t.reminder, t.index, t.id)),
        ListId::Logbook => members.sort_by_key(|t| (std::cmp::Reverse(t.stop_time), std::cmp::Reverse(t.id))),
        ListId::Trash => members.sort_by_key(|t| (std::cmp::Reverse(t.modified), std::cmp::Reverse(t.id))),
        ListId::Inbox | ListId::Anytime | ListId::Someday => members.sort_by_key(|t| (t.index, t.id)),
    }
    members
}

/// Number of open to-dos in `list` (projects are not counted).
pub fn open_count(world: &World, list: ListId, ctx: &Ctx) -> usize {
    world
        .tasks
        .iter()
        .filter(|t| t.kind == Kind::Todo && t.status == Status::Open && in_list(t, list, world, ctx))
        .count()
}

/// (closed, total) to-dos of a project, ignoring trashed ones. Closed = completed or canceled.
pub fn progress(world: &World, project: i64) -> (usize, usize) {
    let children: Vec<&Task> = world.children(project).into_iter().filter(|t| !t.trashed).collect();
    let closed = children.iter().filter(|t| t.status != Status::Open).count();
    (closed, children.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
    use crate::domain::task::{Kind, ListId, Start, Status, Task};
    use crate::domain::world::World;

    const CUTOFF: i64 = 1_000_000;

    fn today() -> Day {
        from_text("2026-10-09").unwrap()
    }

    fn ctx() -> Ctx {
        Ctx { today: today(), now: CUTOFF + 3600, log_cutoff: CUTOFF }
    }

    fn day(offset: i64) -> Option<Day> {
        Some(today() + chrono::Duration::days(offset))
    }

    struct Row {
        start: Start,
        date: Option<Day>,
        evening: bool,
        status: Status,
        stop: Option<i64>,
        trashed: bool,
        lists: &'static [ListId],
    }

    fn task_from(row: &Row) -> Task {
        let mut t = Task::new_open(1, "t");
        t.start = row.start;
        t.start_date = row.date;
        t.evening = row.evening;
        t.status = row.status;
        t.stop_time = row.stop;
        t.trashed = row.trashed;
        t
    }

    #[test]
    fn membership_matches_spec() {
        use ListId::*;
        let open = Status::Open;
        let rows = [
            Row { start: Start::Inbox, date: None, evening: false, status: open, stop: None, trashed: false, lists: &[Inbox] },
            Row { start: Start::Anytime, date: None, evening: false, status: open, stop: None, trashed: false, lists: &[Anytime] },
            Row { start: Start::Anytime, date: day(-1), evening: false, status: open, stop: None, trashed: false, lists: &[Today, Anytime] },
            Row { start: Start::Anytime, date: day(0), evening: true, status: open, stop: None, trashed: false, lists: &[Today, Anytime] },
            Row { start: Start::Later, date: day(1), evening: false, status: open, stop: None, trashed: false, lists: &[Upcoming] },
            Row { start: Start::Later, date: None, evening: false, status: open, stop: None, trashed: false, lists: &[Someday] },
            Row { start: Start::Anytime, date: day(0), evening: false, status: Status::Completed, stop: Some(CUTOFF + 1), trashed: false, lists: &[Today, Anytime] },
            Row { start: Start::Anytime, date: day(0), evening: false, status: Status::Completed, stop: Some(CUTOFF - 1), trashed: false, lists: &[Logbook] },
            Row { start: Start::Inbox, date: None, evening: false, status: Status::Canceled, stop: Some(CUTOFF), trashed: false, lists: &[Logbook] },
            Row { start: Start::Inbox, date: None, evening: false, status: open, stop: None, trashed: true, lists: &[Trash] },
            Row { start: Start::Anytime, date: day(0), evening: false, status: Status::Completed, stop: Some(CUTOFF - 1), trashed: true, lists: &[Trash] },
        ];
        for (i, row) in rows.iter().enumerate() {
            let t = task_from(row);
            let world = World::new(vec![t.clone()], vec![]);
            let actual: Vec<ListId> = ListId::ALL.into_iter().filter(|l| in_list(&t, *l, &world, &ctx())).collect();
            assert_eq!(actual, row.lists, "row {i}");
        }
    }

    #[test]
    fn evening_is_a_today_subset() {
        let mut t = Task::new_open(1, "read");
        t.start = Start::Anytime;
        t.start_date = day(-2);
        t.evening = true;
        assert!(is_today(&t, &ctx()));
        assert!(is_evening(&t, &ctx()));
        t.evening = false;
        assert!(!is_evening(&t, &ctx()));
    }

    #[test]
    fn log_cutoff_modes() {
        assert_eq!(log_cutoff(LogbookMode::Immediately, 500, 100, Some(42)), 500);
        assert_eq!(log_cutoff(LogbookMode::Daily, 500, 100, Some(42)), 100);
        assert_eq!(log_cutoff(LogbookMode::Manual, 500, 100, Some(42)), 42);
        assert_eq!(log_cutoff(LogbookMode::Manual, 500, 100, None), i64::MIN);
        assert_eq!(LogbookMode::default(), LogbookMode::Daily);
    }

    fn today_task(id: i64, today_index: i64, evening: bool) -> Task {
        let mut t = Task::new_open(id, "t");
        t.start = Start::Anytime;
        t.start_date = day(0);
        t.today_index = today_index;
        t.evening = evening;
        t
    }

    fn ids(tasks: &[Task]) -> Vec<i64> {
        tasks.iter().map(|t| t.id).collect()
    }

    #[test]
    fn today_orders_evening_last() {
        let tasks = vec![today_task(1, 5, false), today_task(2, 0, true), today_task(3, 1, false)];
        assert_eq!(ids(&list_tasks(&World::new(tasks, vec![]), ListId::Today, &ctx())), vec![3, 1, 2]);
    }

    #[test]
    fn logbook_newest_first() {
        let mut tasks = Vec::new();
        for (id, stop) in [(1, 10), (2, 30), (3, 20)] {
            let mut t = Task::new_open(id, "t");
            t.status = Status::Completed;
            t.stop_time = Some(stop);
            tasks.push(t);
        }
        assert_eq!(ids(&list_tasks(&World::new(tasks, vec![]), ListId::Logbook, &ctx())), vec![2, 3, 1]);
    }

    #[test]
    fn upcoming_by_date_then_index() {
        let mut tasks = Vec::new();
        for (id, offset, index) in [(1, 3, 0), (2, 1, 5), (3, 1, 2)] {
            let mut t = Task::new_open(id, "t");
            t.start = Start::Later;
            t.start_date = day(offset);
            t.index = index;
            tasks.push(t);
        }
        assert_eq!(ids(&list_tasks(&World::new(tasks, vec![]), ListId::Upcoming, &ctx())), vec![3, 2, 1]);
    }

    #[test]
    fn open_count_ignores_completed() {
        let mut done = today_task(2, 0, false);
        done.status = Status::Completed;
        done.stop_time = Some(CUTOFF + 10);
        let tasks = vec![today_task(1, 0, false), done, today_task(3, 0, true)];
        assert_eq!(open_count(&World::new(tasks, vec![]), ListId::Today, &ctx()), 2);
    }

    fn project(id: i64, start: Start, date: Option<Day>) -> Task {
        let mut p = Task::new_open(id, "project");
        p.kind = Kind::Project;
        p.start = start;
        p.start_date = date;
        p
    }

    fn todo_in(id: i64, project: i64, start: Start, date: Option<Day>) -> Task {
        let mut t = Task::new_open(id, "todo");
        t.project = Some(project);
        t.start = start;
        t.start_date = date;
        t
    }

    fn lists_of(world: &World, id: i64) -> Vec<ListId> {
        let t = world.task(id).unwrap();
        ListId::ALL.into_iter().filter(|l| in_list(t, *l, world, &ctx())).collect()
    }

    #[test]
    fn projects_appear_in_today_upcoming_someday() {
        use ListId::*;
        let world = World::new(
            vec![
                project(1, Start::Anytime, day(0)),
                project(2, Start::Later, day(3)),
                project(3, Start::Later, None),
                project(4, Start::Anytime, None),
            ],
            vec![],
        );
        assert_eq!(lists_of(&world, 1), [Today, Anytime]);
        assert_eq!(lists_of(&world, 2), [Upcoming]);
        assert_eq!(lists_of(&world, 3), [Someday]);
        assert_eq!(lists_of(&world, 4), [Anytime]);
    }

    #[test]
    fn anytime_hides_todos_of_someday_and_upcoming_projects() {
        use ListId::*;
        let world = World::new(
            vec![
                project(1, Start::Anytime, None),
                project(2, Start::Later, None),
                project(3, Start::Later, day(5)),
                todo_in(11, 1, Start::Anytime, None),
                todo_in(12, 2, Start::Anytime, None),
                todo_in(13, 3, Start::Anytime, None),
                todo_in(14, 2, Start::Anytime, day(0)),
            ],
            vec![],
        );
        assert_eq!(lists_of(&world, 11), [Anytime]);
        assert_eq!(lists_of(&world, 12), Vec::<ListId>::new(), "lives inside its Someday project");
        assert_eq!(lists_of(&world, 13), Vec::<ListId>::new(), "lives inside its scheduled project");
        assert_eq!(lists_of(&world, 14), [Today], "a dated to-do still reaches Today");
    }

    #[test]
    fn someday_shows_someday_todos_of_anytime_projects() {
        use ListId::*;
        let world = World::new(
            vec![
                project(1, Start::Anytime, None),
                project(2, Start::Later, None),
                todo_in(11, 1, Start::Later, None),
                todo_in(12, 2, Start::Later, None),
            ],
            vec![],
        );
        assert_eq!(lists_of(&world, 11), [Someday]);
        assert_eq!(lists_of(&world, 12), Vec::<ListId>::new());
    }

    #[test]
    fn project_status_cascades_visibility() {
        use ListId::*;
        let mut done = project(1, Start::Anytime, None);
        done.status = Status::Completed;
        done.stop_time = Some(CUTOFF - 5);
        let mut trashed = project(2, Start::Anytime, None);
        trashed.trashed = true;
        let world = World::new(
            vec![done, trashed, todo_in(11, 1, Start::Anytime, day(0)), todo_in(12, 2, Start::Anytime, day(0))],
            vec![],
        );
        assert_eq!(lists_of(&world, 1), [Logbook]);
        assert_eq!(lists_of(&world, 11), Vec::<ListId>::new(), "open child of a logged project is hidden");
        assert_eq!(lists_of(&world, 2), [Trash]);
        assert_eq!(lists_of(&world, 12), Vec::<ListId>::new(), "child of a trashed project is not listed separately");
    }

    #[test]
    fn logbook_hides_children_of_logged_project() {
        let mut done = project(1, Start::Anytime, None);
        done.status = Status::Completed;
        done.stop_time = Some(CUTOFF - 5);
        let mut child = todo_in(11, 1, Start::Anytime, None);
        child.status = Status::Completed;
        child.stop_time = Some(CUTOFF - 5);
        let mut loose = Task::new_open(12, "loose");
        loose.status = Status::Completed;
        loose.stop_time = Some(CUTOFF - 5);
        let world = World::new(vec![done, child, loose], vec![]);
        assert_eq!(ids(&list_tasks(&world, ListId::Logbook, &ctx())), vec![12, 1]);
    }

    #[test]
    fn headings_never_listed() {
        let mut heading = Task::new_open(2, "Phase 1");
        heading.kind = Kind::Heading;
        heading.project = Some(1);
        heading.start = Start::Anytime;
        let world = World::new(vec![project(1, Start::Anytime, None), heading], vec![]);
        assert_eq!(lists_of(&world, 2), Vec::<ListId>::new());
    }

    #[test]
    fn progress_counts_closed_todos() {
        let mut a = todo_in(11, 1, Start::Anytime, None);
        a.status = Status::Completed;
        let mut b = todo_in(12, 1, Start::Anytime, None);
        b.status = Status::Canceled;
        let mut gone = todo_in(14, 1, Start::Anytime, None);
        gone.trashed = true;
        let world = World::new(vec![project(1, Start::Anytime, None), a, b, todo_in(13, 1, Start::Anytime, None), gone], vec![]);
        assert_eq!(progress(&world, 1), (2, 3));
    }

    fn with_deadline(id: i64, start: Start, date: Option<Day>, deadline: Option<Day>) -> Task {
        let mut t = Task::new_open(id, "due");
        t.start = start;
        t.start_date = date;
        t.deadline = deadline;
        t
    }

    #[test]
    fn deadline_due_without_start_date_is_in_today() {
        use ListId::*;
        let world = World::new(
            vec![
                with_deadline(1, Start::Anytime, None, day(0)),
                with_deadline(2, Start::Later, None, day(-2)),
                with_deadline(3, Start::Inbox, None, day(-1)),
                with_deadline(4, Start::Later, day(3), day(-1)),
            ],
            vec![],
        );
        assert_eq!(lists_of(&world, 1), [Today, Anytime]);
        assert_eq!(lists_of(&world, 2), [Today, Someday], "an overdue someday item surfaces in Today");
        assert_eq!(lists_of(&world, 3), [Inbox, Today]);
        assert_eq!(lists_of(&world, 4), [Upcoming], "an explicit later start date wins");
    }

    #[test]
    fn suppressed_deadline_stays_out_of_today() {
        let mut t = with_deadline(1, Start::Anytime, None, day(0));
        t.deadline_suppressed = day(0);
        let world = World::new(vec![t], vec![]);
        assert_eq!(lists_of(&world, 1), [ListId::Anytime]);
    }

    #[test]
    fn future_deadline_shows_in_upcoming() {
        use ListId::*;
        let world = World::new(
            vec![with_deadline(1, Start::Anytime, None, day(4)), with_deadline(2, Start::Later, day(2), day(9))],
            vec![],
        );
        assert_eq!(lists_of(&world, 1), [Upcoming, Anytime]);
        assert_eq!(lists_of(&world, 2), [Upcoming], "listed once, on its start date");
        let upcoming = list_tasks(&world, Upcoming, &ctx());
        assert_eq!(ids(&upcoming), vec![2, 1], "ordered by the day each shows up");
        assert_eq!(upcoming_day(&upcoming[1]), day(4));
    }

    #[test]
    fn repeat_templates_never_listed() {
        let mut template = Task::new_open(1, "template");
        template.repeat_rule = Some("daily".into());
        template.start = Start::Later;
        template.start_date = day(-1);
        let world = World::new(vec![template.clone()], vec![]);
        assert_eq!(lists_of(&world, 1), Vec::<ListId>::new());
        assert!(!crate::domain::when::due_for_promotion(&template, today()));
    }
}
