//! Desktop notifications: `notify-send` (any freedesktop notification daemon: Omarchy's shell, mako…)
//! or, on macOS, `osascript`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::Result;
use chrono::NaiveDateTime;

use crate::config::Config;
use crate::domain::day;
use crate::domain::task::{Status, Task};
use crate::store::Store;

/// The `--icon` value: the installed icon's path when there is one. A long-running notification
/// daemon (Omarchy's shell) may not see icons installed after it started when looking up a theme
/// name, and draws a missing-image placeholder; a file path always loads.
fn icon_arg(data_home: Option<&Path>) -> String {
    data_home
        .map(|d| d.join("icons/hicolor/scalable/apps/omagtd.svg"))
        .filter(|p| p.is_file())
        .map_or_else(|| "omagtd".to_string(), |p| p.to_string_lossy().into_owned())
}

/// `$XDG_DATA_HOME`, or `~/.local/share` (where install.sh puts the icon).
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// One notification to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    sent: Sent,
}

/// How a sent notice is recorded so it isn't sent again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    Reminder(i64),
    Deadlines,
}

/// The `setting` key holding the day the deadline notification was last sent.
const DEADLINES_SENT_ON: &str = crate::store::NOTICE_SENT_KEY;

/// What is due now, as the settings allow: each reminder whose time has come, and once a day
/// (at or after `deadline_time`) one notice listing open to-dos due today or earlier.
pub fn due(store: &Store, config: &Config, now: NaiveDateTime) -> Result<Vec<Notice>> {
    let today = now.date();
    let mut notices = Vec::new();
    if config.notify_reminders {
        for task in store.due_reminders(now)? {
            let time = task.reminder.map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
            notices.push(Notice { title: task.title, body: format!("Reminder · {time}"), sent: Sent::Reminder(task.id) });
        }
    }
    let sent_today = store.get_setting(DEADLINES_SENT_ON)?.as_deref() == Some(day::to_text(today).as_str());
    if config.notify_deadlines && now.time() >= config.deadline_time && !sent_today {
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
pub fn deliver(store: &Store, config: &Config, now: NaiveDateTime, mut send: impl FnMut(&str, &str) -> bool) -> Result<usize> {
    let today = now.date();
    let mut count = 0;
    for notice in due(store, config, now)? {
        if !send(&notice.title, &notice.body) {
            continue;
        }
        match notice.sent {
            Sent::Reminder(id) => store.mark_reminded(id, today)?,
            Sent::Deadlines => store.set_setting(DEADLINES_SENT_ON, &day::to_text(today))?,
        }
        count += 1;
    }
    Ok(count)
}

/// Shows a notification; returns whether a notifier ran successfully.
pub fn send(title: &str, body: &str) -> bool {
    let quiet = |mut command: Command| {
        command.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    let mut notify_send = Command::new("notify-send");
    let icon = format!("--icon={}", icon_arg(data_home().as_deref()));
    notify_send.args(["--app-name=omagtd", icon.as_str(), title, body]);
    if quiet(notify_send) {
        return true;
    }
    if cfg!(target_os = "macos") {
        let script = format!("display notification {:?} with title {:?}", body, title);
        let mut osascript = Command::new("osascript");
        osascript.args(["-e", &script]);
        return quiet(osascript);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::domain::when::{placement, When};
    use crate::store::{NewTask, Store};
    use chrono::{NaiveDate, NaiveTime};

    fn day(text: &str) -> NaiveDate {
        crate::domain::day::from_text(text).unwrap()
    }

    fn todo(store: &Store, title: &str) -> i64 {
        store.insert(NewTask { title: title.into(), now: 1, ..NewTask::default() }).unwrap()
    }

    fn titles(notices: &[Notice]) -> Vec<(String, String)> {
        notices.iter().map(|n| (n.title.clone(), n.body.clone())).collect()
    }

    #[test]
    fn reminders_respect_the_setting() {
        let store = Store::in_memory().unwrap();
        let today = day("2026-10-10");
        let id = todo(&store, "Call mom");
        store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
        store.set_reminder(id, NaiveTime::from_hms_opt(9, 0, 0), 2).unwrap();
        let at_ten = today.and_hms_opt(10, 0, 0).unwrap();
        let off = Config { notify_reminders: false, notify_deadlines: false, ..Config::default() };
        assert!(due(&store, &off, at_ten).unwrap().is_empty());
        let on = Config { notify_deadlines: false, ..Config::default() };
        assert_eq!(titles(&due(&store, &on, at_ten).unwrap()), [("Call mom".to_string(), "Reminder · 09:00".to_string())]);
    }

    #[test]
    fn deadline_digest_once_a_day_after_its_time() {
        let store = Store::in_memory().unwrap();
        let today = day("2026-10-10");
        for (title, deadline) in [("Taxes", "2026-10-09"), ("Rent", "2026-10-10"), ("Later", "2026-10-11")] {
            let id = todo(&store, title);
            store.set_deadline(id, Some(day(deadline)), 1).unwrap();
        }
        let done = todo(&store, "Done already");
        store.set_deadline(done, Some(today), 1).unwrap();
        store.set_status(done, crate::domain::task::Status::Completed, 2).unwrap();
        let config = Config { notify_reminders: false, ..Config::default() };
        assert!(due(&store, &config, today.and_hms_opt(8, 59, 0).unwrap()).unwrap().is_empty(), "before 09:00");
        let nine = today.and_hms_opt(9, 0, 0).unwrap();
        assert_eq!(titles(&due(&store, &config, nine).unwrap()), [("2 deadlines due".to_string(), "Taxes, Rent".to_string())]);
        let mut sent = Vec::new();
        let count = deliver(&store, &config, nine, |title: &str, _: &str| {
            sent.push(title.to_string());
            true
        })
        .unwrap();
        assert_eq!((count, sent.len()), (1, 1));
        assert!(due(&store, &config, today.and_hms_opt(15, 0, 0).unwrap()).unwrap().is_empty(), "once a day");
        let tomorrow = day("2026-10-11").and_hms_opt(9, 30, 0).unwrap();
        assert_eq!(titles(&due(&store, &config, tomorrow).unwrap())[0].0, "3 deadlines due", "again the next day");
        let off = Config { notify_deadlines: false, ..config };
        assert!(due(&store, &off, tomorrow).unwrap().is_empty());
    }

    #[test]
    fn icon_is_the_installed_file_when_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(icon_arg(Some(dir.path())), "omagtd", "not installed: the theme name");
        let svg = dir.path().join("icons/hicolor/scalable/apps/omagtd.svg");
        std::fs::create_dir_all(svg.parent().unwrap()).unwrap();
        std::fs::write(&svg, "<svg/>").unwrap();
        assert_eq!(icon_arg(Some(dir.path())), svg.to_str().unwrap(), "installed: its path, no theme lookup");
        assert_eq!(icon_arg(None), "omagtd");
    }
}
