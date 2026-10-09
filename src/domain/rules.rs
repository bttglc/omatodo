//! Which list a task belongs to, and in what order, as written down in `docs/list-rules.md`;
//! nothing here reads the clock or the database.

use super::day::Day;
use super::task::{ListId, Start, Status, Task};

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

/// Today, including This Evening.
pub fn is_today(task: &Task, ctx: &Ctx) -> bool {
    is_live(task, ctx)
        && task.start == Start::Anytime
        && task.start_date.is_some_and(|d| d <= ctx.today)
}

pub fn is_evening(task: &Task, ctx: &Ctx) -> bool {
    is_today(task, ctx) && task.evening
}

pub fn in_list(task: &Task, list: ListId, ctx: &Ctx) -> bool {
    match list {
        ListId::Inbox => is_live(task, ctx) && task.start == Start::Inbox,
        ListId::Today => is_today(task, ctx),
        ListId::Upcoming => {
            is_live(task, ctx)
                && task.start == Start::Later
                && task.start_date.is_some_and(|d| d > ctx.today)
        }
        ListId::Anytime => is_live(task, ctx) && task.start == Start::Anytime,
        ListId::Someday => is_live(task, ctx) && task.start == Start::Later && task.start_date.is_none(),
        ListId::Logbook => !task.trashed && is_logged(task, ctx),
        ListId::Trash => task.trashed,
    }
}

/// Members of `list` in display order.
pub fn list_tasks(tasks: &[Task], list: ListId, ctx: &Ctx) -> Vec<Task> {
    let mut members: Vec<Task> = tasks.iter().filter(|t| in_list(t, list, ctx)).cloned().collect();
    match list {
        ListId::Today => members.sort_by_key(|t| (t.evening, t.today_index, t.id)),
        ListId::Upcoming => members.sort_by_key(|t| (t.start_date, t.index, t.id)),
        ListId::Logbook => members.sort_by_key(|t| (std::cmp::Reverse(t.stop_time), std::cmp::Reverse(t.id))),
        ListId::Trash => members.sort_by_key(|t| (std::cmp::Reverse(t.modified), std::cmp::Reverse(t.id))),
        ListId::Inbox | ListId::Anytime | ListId::Someday => members.sort_by_key(|t| (t.index, t.id)),
    }
    members
}

/// Number of open (not completed/canceled) tasks in `list`.
pub fn open_count(tasks: &[Task], list: ListId, ctx: &Ctx) -> usize {
    tasks.iter().filter(|t| t.status == Status::Open && in_list(t, list, ctx)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
    use crate::domain::task::{ListId, Start, Status, Task};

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
            let actual: Vec<ListId> = ListId::ALL.into_iter().filter(|l| in_list(&t, *l, &ctx())).collect();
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
        assert_eq!(ids(&list_tasks(&tasks, ListId::Today, &ctx())), vec![3, 1, 2]);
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
        assert_eq!(ids(&list_tasks(&tasks, ListId::Logbook, &ctx())), vec![2, 3, 1]);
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
        assert_eq!(ids(&list_tasks(&tasks, ListId::Upcoming, &ctx())), vec![3, 2, 1]);
    }

    #[test]
    fn open_count_ignores_completed() {
        let mut done = today_task(2, 0, false);
        done.status = Status::Completed;
        done.stop_time = Some(CUTOFF + 10);
        let tasks = vec![today_task(1, 0, false), done, today_task(3, 0, true)];
        assert_eq!(open_count(&tasks, ListId::Today, &ctx()), 2);
    }
}
