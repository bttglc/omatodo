//! "When" actions (Today, This Evening, a date, Anytime, Someday, Inbox) and the daily
//! promotion of scheduled tasks into Today.

use super::day::Day;
use super::task::{Start, Task};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Today,
    Evening,
    Date(Day),
    Anytime,
    Someday,
    Inbox,
}

/// The fields a When action sets. `to_today_top` asks the store to put the task at the top of Today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub start: Start,
    pub start_date: Option<Day>,
    pub evening: bool,
    pub to_today_top: bool,
}

pub fn placement(when: When, today: Day) -> Placement {
    let place = |start, start_date, evening, to_today_top| Placement { start, start_date, evening, to_today_top };
    match when {
        When::Today => place(Start::Anytime, Some(today), false, true),
        When::Evening => place(Start::Anytime, Some(today), true, true),
        When::Date(d) if d <= today => place(Start::Anytime, Some(d), false, true),
        When::Date(d) => place(Start::Later, Some(d), false, false),
        When::Anytime => place(Start::Anytime, None, false, false),
        When::Someday => place(Start::Later, None, false, false),
        When::Inbox => place(Start::Inbox, None, false, false),
    }
}

/// A scheduled task whose day has come: it turns from Later into Anytime, and so into Today.
pub fn due_for_promotion(task: &Task, today: Day) -> bool {
    !task.is_template() && task.start == Start::Later && task.start_date.is_some_and(|d| d <= today)
}

/// Ids of tasks due for promotion, in the order they should appear at the top of Today.
pub fn promotion_order(tasks: &[Task], today: Day) -> Vec<i64> {
    let mut due: Vec<&Task> = tasks.iter().filter(|t| due_for_promotion(t, today)).collect();
    due.sort_by_key(|t| (t.start_date, t.index, t.id));
    due.into_iter().map(|t| t.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
    use crate::domain::task::{Start, Task};

    fn today() -> Day {
        from_text("2026-10-09").unwrap()
    }

    fn day(offset: i64) -> Day {
        today() + chrono::Duration::days(offset)
    }

    fn p(start: Start, start_date: Option<Day>, evening: bool, to_today_top: bool) -> Placement {
        Placement { start, start_date, evening, to_today_top }
    }

    #[test]
    fn placement_table() {
        let t = today();
        assert_eq!(placement(When::Today, t), p(Start::Anytime, Some(t), false, true));
        assert_eq!(placement(When::Evening, t), p(Start::Anytime, Some(t), true, true));
        assert_eq!(placement(When::Anytime, t), p(Start::Anytime, None, false, false));
        assert_eq!(placement(When::Someday, t), p(Start::Later, None, false, false));
        assert_eq!(placement(When::Inbox, t), p(Start::Inbox, None, false, false));
    }

    #[test]
    fn past_date_goes_to_today() {
        assert_eq!(placement(When::Date(day(-3)), today()), p(Start::Anytime, Some(day(-3)), false, true));
        assert_eq!(placement(When::Date(day(0)), today()), p(Start::Anytime, Some(day(0)), false, true));
    }

    #[test]
    fn future_date_goes_upcoming() {
        assert_eq!(placement(When::Date(day(2)), today()), p(Start::Later, Some(day(2)), false, false));
    }

    fn later(id: i64, date: Option<Day>, index: i64) -> Task {
        let mut t = Task::new_open(id, "t");
        t.start = Start::Later;
        t.start_date = date;
        t.index = index;
        t
    }

    #[test]
    fn promotion_selects_only_due_later_tasks() {
        assert!(due_for_promotion(&later(1, Some(day(0)), 0), today()));
        assert!(due_for_promotion(&later(1, Some(day(-5)), 0), today()));
        assert!(!due_for_promotion(&later(1, Some(day(1)), 0), today()));
        assert!(!due_for_promotion(&later(1, None, 0), today()));
        let mut anytime = later(1, Some(day(-1)), 0);
        anytime.start = Start::Anytime;
        assert!(!due_for_promotion(&anytime, today()));
    }

    #[test]
    fn promotion_order_by_date() {
        let tasks = vec![later(1, Some(day(0)), 0), later(2, Some(day(-2)), 9), later(3, Some(day(0)), -1), later(4, Some(day(3)), 0)];
        assert_eq!(promotion_order(&tasks, today()), vec![2, 3, 1]);
    }
}
