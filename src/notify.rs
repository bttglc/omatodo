//! Desktop notifications: `notify-send` (any freedesktop notification daemon: Omarchy's shell, mako…)
//! or, on macOS, `osascript`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::Result;
use chrono::NaiveDateTime;

use crate::config::Config;
use crate::store::Store;

/// The `--icon` value: the installed icon's path when there is one. A long-running notification
/// daemon (Omarchy's shell) may not see icons installed after it started when looking up a theme
/// name, and draws a missing-image placeholder; a file path always loads.
fn icon_arg(data_home: Option<&Path>) -> String {
    data_home
        .map(|d| d.join("icons/hicolor/scalable/apps/omatodo.svg"))
        .filter(|p| p.is_file())
        .map_or_else(|| "omatodo".to_string(), |p| p.to_string_lossy().into_owned())
}

/// `$XDG_DATA_HOME`, or `~/.local/share` (where install.sh puts the icon).
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

pub use omatodo_core::notify::{Notice, NoticeSettings, Sent};

/// What the settings in `config.toml` ask to be told.
pub fn settings(config: &Config) -> NoticeSettings {
    NoticeSettings { reminders: config.notify_reminders, deadlines: config.notify_deadlines, deadline_time: config.deadline_time }
}

/// What is due now, as the settings allow (see `omatodo_core::notify::due`).
pub fn due(store: &Store, config: &Config, now: NaiveDateTime) -> Result<Vec<Notice>> {
    omatodo_core::notify::due(store, &settings(config), now)
}

/// Sends what is due and records each one that went out; returns how many were sent.
pub fn deliver(store: &Store, config: &Config, now: NaiveDateTime, send: impl FnMut(&str, &str) -> bool) -> Result<usize> {
    omatodo_core::notify::deliver(store, &settings(config), now, send)
}

/// `notify-send`'s arguments. A title is any text (a to-do's): after `--`, so one starting with a
/// dash ("-5kg by June") is never read as an option.
fn notify_send_args(icon: &str, title: &str, body: &str) -> Vec<String> {
    vec!["--app-name=omatodo".into(), format!("--icon={icon}"), "--".into(), title.into(), body.into()]
}

/// Shows a notification; returns whether a notifier ran successfully.
pub fn send(title: &str, body: &str) -> bool {
    let quiet = |mut command: Command| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let mut notify_send = Command::new("notify-send");
    notify_send.args(notify_send_args(&icon_arg(data_home().as_deref()), title, body));
    if quiet(notify_send) {
        return true;
    }
    if cfg!(target_os = "macos") {
        let mut osascript = Command::new("osascript");
        osascript.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 1 of argv) with title (item 2 of argv)",
            "-e",
            "end run",
            "--",
            body,
            title,
        ]);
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

    #[test]
    fn a_title_starting_with_a_dash_is_never_an_option() {
        let args = notify_send_args("omatodo", "-5kg by June", "Reminder · 11:30");
        let dashes = args.iter().position(|a| a == "--").expect("options end before the title");
        assert_eq!(&args[dashes + 1..], ["-5kg by June", "Reminder · 11:30"]);
    }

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
        assert_eq!(icon_arg(Some(dir.path())), "omatodo", "not installed: the theme name");
        let svg = dir.path().join("icons/hicolor/scalable/apps/omatodo.svg");
        std::fs::create_dir_all(svg.parent().unwrap()).unwrap();
        std::fs::write(&svg, "<svg/>").unwrap();
        assert_eq!(icon_arg(Some(dir.path())), svg.to_str().unwrap(), "installed: its path, no theme lookup");
        assert_eq!(icon_arg(None), "omatodo");
    }
}
