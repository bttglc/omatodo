//! Grouping of list rows under headers: Upcoming days/months, Logbook days/months, This Evening.

use chrono::{Datelike, Duration, FixedOffset, NaiveDate, TimeZone};

use super::day::Day;
use super::rules::{is_evening, Ctx};
use super::task::Task;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKey {
    Day(Day),
    Range(Day, Day),
    Later,
    Evening,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub key: SectionKey,
    pub tasks: Vec<Task>,
}

impl Section {
    pub fn plain(title: &str, tasks: Vec<Task>) -> Section {
        Section { title: title.to_string(), key: SectionKey::Plain, tasks }
    }
}

fn last_of_month(day: Day) -> Day {
    let (year, month) = if day.month() == 12 { (day.year() + 1, 1) } else { (day.year(), day.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).expect("valid month start") - Duration::days(1)
}

fn first_of_month(day: Day) -> Day {
    day.with_day(1).expect("day 1 exists")
}

/// `tasks` must already be the Upcoming list in order.
pub fn upcoming_sections(tasks: Vec<Task>, today: Day) -> Vec<Section> {
    let mut sections = Vec::new();
    for offset in 1..=7 {
        let day = today + Duration::days(offset);
        let title = if offset == 1 { "Tomorrow".to_string() } else { day.format("%a %-d").to_string() };
        sections.push(Section { title, key: SectionKey::Day(day), tasks: Vec::new() });
    }

    let mut cursor = today + Duration::days(8);
    if cursor.month() == today.month() {
        let end = last_of_month(cursor);
        let title = format!("Rest of {}", cursor.format("%B"));
        sections.push(Section { title, key: SectionKey::Range(cursor, end), tasks: Vec::new() });
        cursor = end + Duration::days(1);
    }
    // Month sections up to and including the 12th month after today's month.
    let horizon = {
        let mut m = first_of_month(today);
        for _ in 0..12 {
            m = last_of_month(m) + Duration::days(1);
        }
        last_of_month(m)
    };
    while cursor <= horizon {
        let end = last_of_month(cursor);
        let title = if cursor.year() == today.year() {
            cursor.format("%B").to_string()
        } else {
            cursor.format("%B %Y").to_string()
        };
        sections.push(Section { title, key: SectionKey::Range(cursor, end), tasks: Vec::new() });
        cursor = end + Duration::days(1);
    }
    sections.push(Section { title: "Later".to_string(), key: SectionKey::Later, tasks: Vec::new() });

    for task in tasks {
        let Some(date) = task.start_date else { continue };
        let slot = sections.iter_mut().find(|s| match s.key {
            SectionKey::Day(d) => d == date,
            SectionKey::Range(start, end) => start <= date && date <= end,
            SectionKey::Later => true,
            _ => false,
        });
        if let Some(section) = slot {
            section.tasks.push(task);
        }
    }
    sections.retain(|s| matches!(s.key, SectionKey::Day(_)) || !s.tasks.is_empty());
    sections
}

/// `tasks` must already be the Logbook list (newest first).
pub fn logbook_sections(tasks: Vec<Task>, today: Day, offset: FixedOffset) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for task in tasks {
        let stop_day = task
            .stop_time
            .and_then(|t| offset.timestamp_opt(t, 0).single())
            .map(|dt| dt.date_naive())
            .unwrap_or(today);
        let title = if stop_day == today {
            "Today".to_string()
        } else if stop_day == today - Duration::days(1) {
            "Yesterday".to_string()
        } else {
            stop_day.format("%B %Y").to_string()
        };
        match sections.last_mut() {
            Some(last) if last.title == title => last.tasks.push(task),
            _ => sections.push(Section::plain(&title, vec![task])),
        }
    }
    sections
}

/// `tasks` must already be the Today list (day items first, then evening items).
pub fn today_sections(tasks: Vec<Task>, ctx: &Ctx) -> Vec<Section> {
    let (evening, day): (Vec<Task>, Vec<Task>) = tasks.into_iter().partition(|t| is_evening(t, ctx));
    let mut sections = vec![Section::plain("", day)];
    if !evening.is_empty() {
        sections.push(Section { title: "This Evening".to_string(), key: SectionKey::Evening, tasks: evening });
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
    use crate::domain::rules::Ctx;
    use crate::domain::task::{Start, Status, Task};
    use chrono::{FixedOffset, TimeZone};

    fn d(text: &str) -> Day {
        from_text(text).unwrap()
    }

    fn scheduled(id: i64, date: &str) -> Task {
        let mut t = Task::new_open(id, "t");
        t.start = Start::Later;
        t.start_date = Some(d(date));
        t
    }

    fn titles(sections: &[Section]) -> Vec<String> {
        sections.iter().map(|s| s.title.clone()).collect()
    }

    fn ids(section: &Section) -> Vec<i64> {
        section.tasks.iter().map(|t| t.id).collect()
    }

    #[test]
    fn upcoming_has_seven_day_headers_when_empty() {
        let sections = upcoming_sections(vec![], d("2026-10-09"));
        assert_eq!(titles(&sections), ["Tomorrow", "Sun 11", "Mon 12", "Tue 13", "Wed 14", "Thu 15", "Fri 16"]);
        assert_eq!(sections[0].key, SectionKey::Day(d("2026-10-10")));
        assert_eq!(sections[6].key, SectionKey::Day(d("2026-10-16")));
    }

    #[test]
    fn upcoming_places_tasks_in_day_month_later() {
        let tasks = vec![
            scheduled(1, "2026-10-10"),
            scheduled(2, "2026-10-16"),
            scheduled(3, "2026-10-17"),
            scheduled(4, "2026-11-18"),
            scheduled(5, "2027-01-17"),
            scheduled(6, "2028-02-21"),
        ];
        let sections = upcoming_sections(tasks, d("2026-10-09"));
        assert_eq!(
            titles(&sections)[7..],
            ["Rest of October", "November", "January 2027", "Later"]
        );
        assert_eq!(ids(&sections[0]), [1]);
        assert_eq!(ids(&sections[6]), [2]);
        assert_eq!(sections[7].key, SectionKey::Range(d("2026-10-17"), d("2026-10-31")));
        assert_eq!(ids(&sections[7]), [3]);
        assert_eq!(ids(&sections[8]), [4]);
        assert_eq!(ids(&sections[9]), [5]);
        assert_eq!(sections[10].key, SectionKey::Later);
        assert_eq!(ids(&sections[10]), [6]);
    }

    #[test]
    fn rest_of_month_omitted_at_month_end() {
        let sections = upcoming_sections(vec![scheduled(1, "2026-11-10")], d("2026-10-28"));
        assert_eq!(titles(&sections)[0], "Tomorrow");
        assert_eq!(sections[6].key, SectionKey::Day(d("2026-11-04")));
        assert_eq!(titles(&sections)[7..], ["November"]);
        assert_eq!(sections[7].key, SectionKey::Range(d("2026-11-05"), d("2026-11-30")));
    }

    #[test]
    fn logbook_groups_today_yesterday_months() {
        let tz = FixedOffset::east_opt(2 * 3600).unwrap();
        let at = |s: &str| {
            let naive = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
            tz.from_local_datetime(&naive).unwrap().timestamp()
        };
        let mut tasks = Vec::new();
        for (id, when) in [(1, "2026-10-09 08:00"), (2, "2026-10-08 23:30"), (3, "2026-10-02 10:00"), (4, "2026-09-30 10:00"), (5, "2025-12-01 09:00")] {
            let mut t = Task::new_open(id, "t");
            t.status = Status::Completed;
            t.stop_time = Some(at(when));
            tasks.push(t);
        }
        let sections = logbook_sections(tasks, d("2026-10-09"), tz);
        assert_eq!(titles(&sections), ["Today", "Yesterday", "October 2026", "September 2026", "December 2025"]);
        assert_eq!(ids(&sections[2]), [3]);
    }

    #[test]
    fn today_sections_split_evening() {
        let ctx = Ctx { today: d("2026-10-09"), now: 0, log_cutoff: i64::MIN };
        let mut a = Task::new_open(1, "a");
        a.start = Start::Anytime;
        a.start_date = Some(d("2026-10-09"));
        let mut b = a.clone();
        b.id = 2;
        b.evening = true;
        let sections = today_sections(vec![a.clone(), b], &ctx);
        assert_eq!(titles(&sections), ["", "This Evening"]);
        assert_eq!(sections[1].key, SectionKey::Evening);
        assert_eq!(ids(&sections[1]), [2]);
        let only_day = today_sections(vec![a], &ctx);
        assert_eq!(titles(&only_day), [""]);
    }
}
