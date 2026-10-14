//! What is due to be said now: each reminder whose time has come, and once a day the deadlines due
//! today or earlier. How it is said is each app's (a desktop notification, a phone notification).

use anyhow::Result;
use chrono::{NaiveDateTime, NaiveTime};

use crate::domain::day;
use crate::domain::task::{Status, Task};
use crate::store::Store;

/// What the person asked to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeSettings {
    pub reminders: bool,
    pub deadlines: bool,
    /// When the day's deadline notice is given.
    pub deadline_time: NaiveTime,
}

/// One notification to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub sent: Sent,
}

/// How a sent notice is recorded so it isn't sent again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Reminder(i64),
    Deadlines,
}

/// The `setting` key holding the day the deadline notification was last sent.
const DEADLINES_SENT_ON: &str = crate::store::NOTICE_SENT_KEY;

/// What is due now, as the settings allow: each reminder whose time has come, and once a day
/// (at or after `deadline_time`) one notice listing open to-dos due today or earlier.
pub fn due(store: &Store, settings: &NoticeSettings, now: NaiveDateTime) -> Result<Vec<Notice>> {
    let today = now.date();
    let mut notices = Vec::new();
    if settings.reminders {
        for task in store.due_reminders(now)? {
            let time = task.reminder.map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
            notices.push(Notice { title: task.title, body: format!("Reminder · {time}"), sent: Sent::Reminder(task.id) });
        }
    }
    let sent_today = store.get_setting(DEADLINES_SENT_ON)?.as_deref() == Some(day::to_text(today).as_str());
    if settings.deadlines && now.time() >= settings.deadline_time && !sent_today {
        let mut overdue: Vec<Task> = store
            .all_tasks()?
            .into_iter()
            .filter(|t| t.status == Status::Open && !t.trashed && !t.is_template() && t.deadline.is_some_and(|d| d <= today))
            .collect();
        overdue.sort_by_key(|t| (t.deadline, t.id));
        if !overdue.is_empty() {
            let n = overdue.len();
            let mut body = overdue.iter().take(3).map(|t| t.title.as_str()).collect::<Vec<_>>().join(", ");
            if n > 3 {
                body.push_str(&format!(" (+{} more)", n - 3));
            }
            let title = if n == 1 { "1 deadline due".to_string() } else { format!("{n} deadlines due") };
            notices.push(Notice { title, body, sent: Sent::Deadlines });
        }
    }
    Ok(notices)
}

/// Sends what is due and records each one that went out, so nothing is sent twice.
/// Returns how many were sent.
pub fn deliver(store: &Store, settings: &NoticeSettings, now: NaiveDateTime, mut send: impl FnMut(&str, &str) -> bool) -> Result<usize> {
    let today = now.date();
    // Holding the write lock from reading what is due to recording it as sent: another process
    // delivering at the same moment (the window and the timer) waits, then finds it sent.
    let tx = store.write_tx()?;
    let mut count = 0;
    for notice in due(store, settings, now)? {
        if !send(&notice.title, &notice.body) {
            continue;
        }
        match notice.sent {
            Sent::Reminder(id) => store.mark_reminded(id, today)?,
            Sent::Deadlines => store.set_setting(DEADLINES_SENT_ON, &day::to_text(today))?,
        }
        count += 1;
    }
    tx.commit()?;
    Ok(count)
}


/// Records that a notice went out, so it isn't given again (a reminder once per day it is due).
pub fn mark_sent(store: &Store, sent: Sent, today: day::Day) -> Result<()> {
    match sent {
        Sent::Reminder(id) => store.mark_reminded(id, today),
        Sent::Deadlines => store.set_setting(DEADLINES_SENT_ON, &day::to_text(today)),
    }
}

/// When something next becomes due after `now` (a reminder's time, or the day's deadline notice),
/// for a phone to wake at; none when nothing is waiting.
pub fn next_due(store: &Store, settings: &NoticeSettings, now: NaiveDateTime) -> Result<Option<NaiveDateTime>> {
    let mut next: Option<NaiveDateTime> = None;
    let mut consider = |at: NaiveDateTime| {
        if at > now && next.is_none_or(|n| at < n) {
            next = Some(at);
        }
    };
    if settings.reminders {
        for task in store.all_tasks()? {
            if task.status != Status::Open || task.trashed || task.is_template() {
                continue;
            }
            if let (Some(day), Some(time)) = (task.start_date, task.reminder)
                && task.reminded_on != Some(day)
            {
                consider(day.and_time(time));
            }
        }
    }
    if settings.deadlines {
        let today = now.date();
        let sent_today = store.get_setting(DEADLINES_SENT_ON)?.as_deref() == Some(day::to_text(today).as_str());
        let open_deadline = store.all_tasks()?.iter().any(|t| t.status == Status::Open && !t.trashed && !t.is_template() && t.deadline.is_some());
        if open_deadline {
            let first = if sent_today || now.time() >= settings.deadline_time { today.succ_opt().unwrap_or(today) } else { today };
            consider(first.and_time(settings.deadline_time));
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::when::{placement, When};
    use crate::store::NewTask;

    fn settings() -> NoticeSettings {
        NoticeSettings { reminders: true, deadlines: true, deadline_time: NaiveTime::from_hms_opt(9, 0, 0).unwrap() }
    }

    fn at(day: &str, hour: u32, minute: u32) -> NaiveDateTime {
        day::from_text(day).unwrap().and_hms_opt(hour, minute, 0).unwrap()
    }

    fn reminder(store: &Store, title: &str, day_text: &str, hour: u32) -> i64 {
        let id = store.insert(NewTask { title: title.into(), now: 1, ..NewTask::default() }).unwrap();
        let day = day::from_text(day_text).unwrap();
        store.apply_placement(id, &placement(When::Date(day), day), 2).unwrap();
        store.set_reminder(id, NaiveTime::from_hms_opt(hour, 0, 0), 3).unwrap();
        id
    }

    #[test]
    fn due_lists_reminders_and_one_deadline_notice() {
        let store = Store::in_memory().unwrap();
        let id = reminder(&store, "Call mom", "2026-10-12", 8);
        let due_id = store.insert(NewTask { title: "Pay rent".into(), now: 1, ..NewTask::default() }).unwrap();
        store.set_deadline(due_id, day::from_text("2026-10-12"), 2).unwrap();
        let notices = due(&store, &settings(), at("2026-10-12", 9, 30)).unwrap();
        let titles: Vec<&str> = notices.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Call mom", "1 deadline due"]);
        for notice in notices {
            mark_sent(&store, notice.sent, day::from_text("2026-10-12").unwrap()).unwrap();
        }
        assert!(due(&store, &settings(), at("2026-10-12", 10, 0)).unwrap().is_empty(), "each said once");
        let _ = id;
    }

    #[test]
    fn next_due_is_the_earliest_waiting_reminder() {
        let store = Store::in_memory().unwrap();
        reminder(&store, "Later", "2026-10-13", 18);
        reminder(&store, "Sooner", "2026-10-12", 15);
        assert_eq!(next_due(&store, &settings(), at("2026-10-12", 10, 0)).unwrap(), Some(at("2026-10-12", 15, 0)));
        assert_eq!(next_due(&store, &settings(), at("2026-10-12", 16, 0)).unwrap(), Some(at("2026-10-13", 18, 0)));
        let empty = Store::in_memory().unwrap();
        assert_eq!(next_due(&empty, &settings(), at("2026-10-12", 10, 0)).unwrap(), None);
    }

    #[test]
    fn two_processes_delivering_at_once_send_a_reminder_once() {
        // The window and the timer both deliver at the turn of the minute.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("omatodo.db");
        let window = Store::open(&path).unwrap();
        reminder(&window, "Call mom", "2026-10-12", 8);
        let timer = Store::open(&path).unwrap();
        let now = at("2026-10-12", 9, 0);
        let mut sent = 0;
        let mut timer_sent = 0;
        deliver(&window, &settings(), now, |_, _| {
            // While the window is sending, the timer's minute comes.
            timer_sent = deliver(&timer, &settings(), now, |_, _| true).unwrap_or(0);
            sent += 1;
            true
        })
        .unwrap();
        assert_eq!(sent + timer_sent, 1);
    }
}
