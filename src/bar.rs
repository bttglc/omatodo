//! Today for the Omarchy bar (or Waybar): `omagtd bar` prints one JSON line whenever it changes.

use std::path::PathBuf;

use chrono::{DateTime, Local};

use crate::config::{Config, Icons};
use crate::domain::rules::{list_tasks, open_count, Ctx};
use crate::domain::sections::today_sections;
use crate::domain::task::{ListId, Status};
use crate::domain::world::World;
use crate::store::Store;
use crate::ui::icons;

/// The most to-dos the tooltip lists.
const MAX_ROWS: usize = 8;

/// One state of the bar widget, in Waybar's custom-module shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarLine {
    pub text: String,
    pub tooltip: String,
    /// `empty`, `todo` or `error`.
    pub class: &'static str,
}

impl BarLine {
    /// One line of JSON (newlines in titles are escaped).
    pub fn to_json(&self) -> String {
        serde_json::json!({ "text": self.text, "tooltip": self.tooltip, "class": self.class }).to_string()
    }
}

/// The Today icon with the number of open to-dos, and Today's list in the tooltip.
pub fn line(world: &World, ctx: &Ctx, holiday: Option<&str>, icon_set: Icons) -> BarLine {
    let icon = icons::list(icon_set, ListId::Today);
    let count = open_count(world, ListId::Today, ctx);
    let mut tooltip = vec![format!("Today · {}", ctx.today.format("%a, %b %-d"))];
    if let Some(holiday) = holiday {
        tooltip[0].push_str(&format!(" · {holiday}"));
    }
    let open: Vec<_> = list_tasks(world, ListId::Today, ctx).into_iter().filter(|t| t.status == Status::Open).collect();
    let mut shown = 0;
    for section in today_sections(open, ctx) {
        if shown == MAX_ROWS {
            break;
        }
        if !section.title.is_empty() {
            tooltip.push(section.title.clone());
        }
        for task in section.tasks.iter().take(MAX_ROWS - shown) {
            tooltip.push(match task.reminder {
                Some(time) => format!("{}  {}", time.format("%H:%M"), task.title),
                None => task.title.clone(),
            });
            shown += 1;
        }
    }
    if count > shown {
        tooltip.push(format!("…and {} more", count - shown));
    }
    if count == 0 {
        tooltip.push("Nothing planned for today".to_string());
    }
    BarLine {
        text: if count == 0 { icon.to_string() } else { format!("{icon} {count}") },
        tooltip: tooltip.join("\n"),
        class: if count == 0 { "empty" } else { "todo" },
    }
}

/// What the bar shows when the database can't be read.
pub fn error_line(reason: &str, icon_set: Icons) -> BarLine {
    BarLine {
        text: format!("{} ?", icons::list(icon_set, ListId::Today)),
        tooltip: format!("omagtd: {reason}"),
        class: "error",
    }
}

/// Decides when the bar needs a new line: when another window changed the database, or the
/// minute (and so maybe the day) moved on, and the line came out different.
pub struct Watcher {
    path: PathBuf,
    config: Config,
    store: Option<Store>,
    seen: Option<(i64, i64)>,
    last: Option<String>,
}

impl Watcher {
    pub fn new(path: PathBuf, config: Config) -> Watcher {
        Watcher { path, config, store: None, seen: None, last: None }
    }

    /// The JSON line to print now, if it differs from the last one printed.
    pub fn poll(&mut self, now: DateTime<Local>) -> Option<String> {
        let line = match self.check(now) {
            Ok(None) => return None,
            Ok(Some(line)) => line,
            Err(e) => {
                // Start again from scratch next time: the database may come back.
                (self.store, self.seen) = (None, None);
                error_line(&format!("{e:#}"), self.config.icons)
            }
        };
        let json = line.to_json();
        if self.last.as_deref() == Some(json.as_str()) {
            return None;
        }
        self.last = Some(json.clone());
        Some(json)
    }

    /// The current line, or `None` when nothing that could change it has happened.
    fn check(&mut self, now: DateTime<Local>) -> anyhow::Result<Option<BarLine>> {
        if self.store.is_none() {
            self.store = Some(Store::open(&self.path)?);
        }
        let store = self.store.as_ref().expect("just opened");
        let seen = (store.data_version()?, now.timestamp().div_euclid(60));
        if self.seen == Some(seen) {
            return Ok(None);
        }
        self.seen = Some(seen);
        let ctx = Ctx { today: now.date_naive(), now: now.timestamp(), log_cutoff: i64::MIN };
        let world = World::new(store.all_tasks()?, store.all_areas()?);
        let holiday = match &self.config.holidays {
            Some(country) => store.holidays_between(country, ctx.today, ctx.today)?.into_iter().next().map(|(_, name)| name),
            None => None,
        };
        Ok(Some(line(&world, &ctx, holiday.as_deref(), self.config.icons)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::task::{Start, Status};
    use crate::store::{NewTask, Store};
    use chrono::{Local, NaiveTime, TimeZone};

    fn at(day: u32, hour: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, day, hour, 0, 0).single().unwrap()
    }

    fn today_todo(store: &Store, title: &str, day: u32, evening: bool) -> i64 {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 10, day);
        store
            .insert(NewTask { title: title.to_string(), start: Start::Anytime, start_date: date, evening, now: 1, ..NewTask::default() })
            .unwrap()
    }

    fn world(store: &Store) -> World {
        World::new(store.all_tasks().unwrap(), store.all_areas().unwrap())
    }

    fn ctx(now: DateTime<Local>) -> Ctx {
        Ctx { today: now.date_naive(), now: now.timestamp(), log_cutoff: i64::MIN }
    }

    fn tooltip_lines(line: &BarLine) -> Vec<&str> {
        line.tooltip.lines().collect()
    }

    #[test]
    fn line_counts_open_todos_in_today() {
        let store = Store::in_memory().unwrap();
        let empty = line(&world(&store), &ctx(at(10, 10)), None, Icons::Nerd);
        assert_eq!((empty.text.as_str(), empty.class), ("\u{f005}", "empty"));
        assert_eq!(empty.tooltip, "Today · Sat, Oct 10\nNothing planned for today");

        today_todo(&store, "Call mom", 10, false);
        let dentist = today_todo(&store, "Dentist", 10, false);
        store.set_reminder(dentist, NaiveTime::from_hms_opt(15, 0, 0), 1).unwrap();
        today_todo(&store, "Read", 10, true);
        let done = today_todo(&store, "Done already", 10, false);
        store.set_status(done, Status::Completed, 2).unwrap();
        today_todo(&store, "Tomorrow's", 11, false);
        let some = line(&world(&store), &ctx(at(10, 10)), None, Icons::Nerd);
        assert_eq!((some.text.as_str(), some.class), ("\u{f005} 3", "todo"));
        assert_eq!(tooltip_lines(&some), ["Today · Sat, Oct 10", "15:00  Dentist", "Call mom", "This Evening", "Read"]);
    }

    #[test]
    fn line_caps_the_tooltip_at_eight() {
        let store = Store::in_memory().unwrap();
        for n in 1..=11 {
            today_todo(&store, &format!("Item {n}"), 10, false);
        }
        let line = line(&world(&store), &ctx(at(10, 10)), None, Icons::Nerd);
        let lines = tooltip_lines(&line);
        assert_eq!(lines.len(), 10, "{lines:?}");
        assert_eq!(lines[8], "Item 8");
        assert_eq!(lines[9], "…and 3 more");
    }

    #[test]
    fn line_shows_the_holiday_and_ascii_icons() {
        let store = Store::in_memory().unwrap();
        today_todo(&store, "Call mom", 10, false);
        let line = line(&world(&store), &ctx(at(10, 10)), Some("Columbus Day"), Icons::Ascii);
        assert_eq!(line.text, "* 1");
        assert_eq!(tooltip_lines(&line)[0], "Today · Sat, Oct 10 · Columbus Day");
    }

    #[test]
    fn line_is_valid_json_for_any_title() {
        let store = Store::in_memory().unwrap();
        for title in ["He said \"hi\" \\ ok", "🎉 party", "two\nlines"] {
            today_todo(&store, title, 10, false);
        }
        let line = line(&world(&store), &ctx(at(10, 10)), None, Icons::Nerd);
        let json = line.to_json();
        assert!(!json.contains('\n'), "one line: {json}");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["tooltip"], line.tooltip);
        assert_eq!(value["text"], "\u{f005} 3");
        assert_eq!(value["class"], "todo");
    }

    #[test]
    fn watcher_prints_on_change_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("omagtd.db");
        let mut watcher = Watcher::new(path.clone(), Config::default());
        let first = watcher.poll(at(10, 10)).expect("a line at start");
        assert!(first.contains("\"empty\""), "{first}");
        assert_eq!(watcher.poll(at(10, 10)), None, "nothing changed");

        let other = Store::open(&path).unwrap();
        today_todo(&other, "Call mom", 10, false);
        today_todo(&other, "Tomorrow's", 11, false);
        let added = watcher.poll(at(10, 10)).expect("another window added a to-do");
        assert!(added.contains("\u{f005} 1"), "{added}");
        assert_eq!(watcher.poll(at(10, 10) + chrono::Duration::minutes(1)), None, "a new minute, same line");

        let next_day = watcher.poll(at(11, 0) + chrono::Duration::minutes(1)).expect("a new day");
        assert!(next_day.contains("Tomorrow's") && next_day.contains("Sun, Oct 11"), "{next_day}");
    }

    #[test]
    fn watcher_recovers_from_a_missing_database() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("not-yet");
        let mut watcher = Watcher::new(folder.join("omagtd.db"), Config::default());
        let error = watcher.poll(at(10, 10)).expect("an error line");
        assert!(error.contains("\"error\"") && error.contains("\u{f005} ?"), "{error}");
        std::fs::create_dir_all(&folder).unwrap();
        let fine = watcher.poll(at(10, 10)).expect("it recovers");
        assert!(fine.contains("\"empty\""), "{fine}");
    }
}
