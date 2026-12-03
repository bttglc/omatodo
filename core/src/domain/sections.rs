//! Grouping of list rows under headers: Upcoming days/months, Logbook days/months, areas and projects.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, FixedOffset, NaiveDate, TimeZone};

use super::day::Day;
use super::rules::{is_live, Ctx};
use super::task::{Kind, ListId, Task};
use super::world::World;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKey {
    Day(Day),
    Range(Day, Day),
    Later,
    Plain,
    /// Header standing for a project (opens it).
    Project(i64),
    /// Header standing for an area (opens it).
    Area(i64),
    /// A heading inside a project view.
    Heading(i64),
    /// Repeat templates at the end of Upcoming.
    Repeating,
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

fn last_of_month(day: Day) -> Option<Day> {
    let (year, month) = if day.month() == 12 { (day.year().checked_add(1)?, 1) } else { (day.year(), day.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).and_then(|d| d.pred_opt())
}

fn first_of_month(day: Day) -> Day {
    day.with_day(1).unwrap_or(day)
}

/// `tasks` must already be the Upcoming list in order. Day headers name their holiday; a month
/// with a holiday keeps its section even without to-dos.
pub fn upcoming_sections(tasks: Vec<Task>, today: Day, holidays: &[(Day, String)]) -> Vec<Section> {
    let mut sections = Vec::new();
    for offset in 1..=7 {
        let Some(day) = today.checked_add_signed(Duration::days(offset)) else { break };
        let mut title = if offset == 1 { "Tomorrow".to_string() } else { day.format("%a %-d").to_string() };
        for (_, name) in holidays.iter().filter(|(d, _)| *d == day) {
            title.push_str(" · ");
            title.push_str(name);
        }
        sections.push(Section { title, key: SectionKey::Day(day), tasks: Vec::new() });
    }

    if let Some(mut cursor) = today.checked_add_signed(Duration::days(8)) {
        if cursor.month() == today.month()
            && let Some(end) = last_of_month(cursor)
        {
            let title = format!("Rest of {}", cursor.format("%B"));
            sections.push(Section { title, key: SectionKey::Range(cursor, end), tasks: Vec::new() });
            cursor = match end.succ_opt() {
                Some(next) => next,
                None => {
                    sections.push(Section { title: "Later".to_string(), key: SectionKey::Later, tasks: Vec::new() });
                    return fill_upcoming(sections, tasks, holidays);
                }
            };
        }
        // Month sections up to and including the 12th month after today's month.
        let horizon = {
            let mut m = Some(first_of_month(today));
            for _ in 0..12 {
                m = m.and_then(last_of_month).and_then(|d| d.succ_opt());
            }
            m.and_then(last_of_month).unwrap_or(NaiveDate::MAX)
        };
        while cursor <= horizon {
            let Some(end) = last_of_month(cursor) else { break };
            let title = if cursor.year() == today.year() {
                cursor.format("%B").to_string()
            } else {
                cursor.format("%B %Y").to_string()
            };
            sections.push(Section { title, key: SectionKey::Range(cursor, end), tasks: Vec::new() });
            let Some(next) = end.succ_opt() else { break };
            cursor = next;
        }
    }
    sections.push(Section { title: "Later".to_string(), key: SectionKey::Later, tasks: Vec::new() });
    fill_upcoming(sections, tasks, holidays)
}

fn fill_upcoming(mut sections: Vec<Section>, tasks: Vec<Task>, holidays: &[(Day, String)]) -> Vec<Section> {
    for task in tasks {
        let Some(date) = super::rules::upcoming_day(&task) else { continue };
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
    let has_holiday = |s: &Section| match s.key {
        SectionKey::Range(start, end) => holidays.iter().any(|(d, _)| start <= *d && *d <= end),
        _ => false,
    };
    sections.retain(|s| matches!(s.key, SectionKey::Day(_)) || !s.tasks.is_empty() || has_holiday(s));
    sections
}

/// `tasks` must already be the Logbook list (newest first).
pub fn logbook_sections(tasks: Vec<Task>, today: Day, offset: FixedOffset) -> Vec<Section> {
    let yesterday = today.pred_opt();
    let mut sections: Vec<Section> = Vec::new();
    for task in tasks {
        let stop_day = task
            .stop_time
            .and_then(|t| offset.timestamp_opt(t, 0).single())
            .map(|dt| dt.date_naive())
            .unwrap_or(today);
        let title = if stop_day == today {
            "Today".to_string()
        } else if Some(stop_day) == yesterday {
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

/// Anytime and Someday: loose to-dos, then projects without an area, then each area with its loose
/// to-dos followed by its projects. In Anytime, member projects head their own section; in Someday
/// they are rows of their container, and to-dos of active projects are grouped under them.
pub fn grouped_sections(world: &World, list: ListId, members: Vec<Task>, _ctx: &Ctx) -> Vec<Section> {
    let projects_head = list == ListId::Anytime;

    // Single pass: collect section projects (deduplicated via HashSet) and bucket owned tasks.
    let mut seen_projects: HashSet<i64> = HashSet::new();
    let mut section_projects: Vec<&Task> = Vec::new();
    let mut loose_by_area: HashMap<Option<i64>, Vec<Task>> = HashMap::new();
    let mut tasks_by_project: HashMap<i64, Vec<Task>> = HashMap::new();

    for t in members {
        match t.kind {
            Kind::Project if projects_head => {
                if seen_projects.insert(t.id)
                    && let Some(p) = world.task(t.id)
                {
                    section_projects.push(p);
                }
            }
            Kind::Todo => {
                if let Some(p) = world.project_of(&t) {
                    if seen_projects.insert(p.id) {
                        section_projects.push(p);
                    }
                    tasks_by_project.entry(p.id).or_default().push(t);
                } else {
                    loose_by_area.entry(t.area).or_default().push(t);
                }
            }
            _ => {
                // Non-heading projects (Someday) stay as loose rows in their area.
                loose_by_area.entry(t.area).or_default().push(t);
            }
        }
    }
    section_projects.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));

    let mut projects_by_area: HashMap<Option<i64>, Vec<&Task>> = HashMap::new();
    for p in section_projects {
        projects_by_area.entry(p.area).or_default().push(p);
    }

    let make_project_section = |p: &Task, tasks_by_project: &mut HashMap<i64, Vec<Task>>| Section {
        title: p.title.clone(),
        key: SectionKey::Project(p.id),
        tasks: tasks_by_project.remove(&p.id).unwrap_or_default(),
    };

    let mut sections = vec![Section::plain("", loose_by_area.remove(&None).unwrap_or_default())];
    if let Some(no_area_projects) = projects_by_area.remove(&None) {
        for p in no_area_projects {
            sections.push(make_project_section(p, &mut tasks_by_project));
        }
    }
    let mut areas: Vec<_> = world.areas.iter().collect();
    areas.sort_by(|a, b| (a.index, a.uid.as_str()).cmp(&(b.index, b.uid.as_str())));
    for area in areas {
        let area_projects = projects_by_area.remove(&Some(area.id)).unwrap_or_default();
        let loose = loose_by_area.remove(&Some(area.id)).unwrap_or_default();
        if loose.is_empty() && area_projects.is_empty() {
            continue;
        }
        sections.push(Section { title: area.title.clone(), key: SectionKey::Area(area.id), tasks: loose });
        for p in area_projects {
            sections.push(make_project_section(p, &mut tasks_by_project));
        }
    }
    sections.retain(|s| !(s.key == SectionKey::Plain && s.tasks.is_empty()));
    sections
}

/// A project's live to-dos: loose ones first, then one section per live heading (kept even when empty).
pub fn project_sections(world: &World, project: i64, ctx: &Ctx) -> Vec<Section> {
    let mut loose = Vec::new();
    let mut by_heading: HashMap<i64, Vec<Task>> = HashMap::new();
    for t in world.children_iter(project).filter(|t| is_live(t, ctx)) {
        match t.heading {
            None => loose.push(t.clone()),
            Some(h) => by_heading.entry(h).or_default().push(t.clone()),
        }
    }
    let mut sections = vec![Section::plain("", loose)];
    for heading in world.headings_iter(project).filter(|h| is_live(h, ctx)) {
        sections.push(Section {
            title: heading.title.clone(),
            key: SectionKey::Heading(heading.id),
            tasks: by_heading.remove(&heading.id).unwrap_or_default(),
        });
    }
    sections
}

/// An area's live loose to-dos, then its live projects (Someday ones last).
pub fn area_sections(world: &World, area: i64, ctx: &Ctx) -> Vec<Section> {
    let mut todos: Vec<Task> = Vec::new();
    let mut projects: Vec<Task> = Vec::new();
    for t in &world.tasks {
        if t.area != Some(area) || !is_live(t, ctx) {
            continue;
        }
        match t.kind {
            Kind::Todo if !t.is_template() => todos.push(t.clone()),
            Kind::Project => projects.push(t.clone()),
            _ => {}
        }
    }
    todos.sort_by(|a, b| (a.index, a.created, a.uid.as_str()).cmp(&(b.index, b.created, b.uid.as_str())));
    projects.sort_by(|a, b| {
        (super::rules::bucket(a, ctx) == super::rules::Bucket::Someday, a.index, a.created, a.uid.as_str()).cmp(&(
            super::rules::bucket(b, ctx) == super::rules::Bucket::Someday,
            b.index,
            b.created,
            b.uid.as_str(),
        ))
    });
    vec![Section::plain("", todos), Section::plain("", projects)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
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
        let sections = upcoming_sections(vec![], d("2026-10-09"), &[]);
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
        let sections = upcoming_sections(tasks, d("2026-10-09"), &[]);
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
        let sections = upcoming_sections(vec![scheduled(1, "2026-11-10")], d("2026-10-28"), &[]);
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
}

#[cfg(test)]
mod hierarchy_tests {
    use super::*;
    use crate::domain::area::Area;
    use crate::domain::day::from_text;
    use crate::domain::rules::{list_tasks, Ctx};
    use crate::domain::task::{Kind, ListId, Start, Status, Task};
    use crate::domain::world::World;

    fn ctx() -> Ctx {
        Ctx { today: from_text("2026-10-10").unwrap(), now: 0, log_cutoff: 0 }
    }

    fn task(id: i64, kind: Kind, start: Start, project: Option<i64>, area: Option<i64>, heading: Option<i64>) -> Task {
        let mut t = Task::new_open(id, &format!("T{id}"));
        t.kind = kind;
        t.start = start;
        t.project = project;
        t.area = area;
        t.heading = heading;
        t.index = id;
        t
    }

    fn shape(sections: &[Section]) -> Vec<(String, Vec<i64>)> {
        sections.iter().map(|s| (s.title.clone(), s.tasks.iter().map(|t| t.id).collect())).collect()
    }

    fn world() -> World {
        use Kind::*;
        let a = Start::Anytime;
        World::new(
            vec![
                task(1, Todo, a, None, None, None),            // loose
                task(2, Project, a, None, None, None),         // project without area
                task(3, Todo, a, Some(2), None, None),
                task(4, Project, a, None, Some(100), None),    // project in area Home
                task(5, Todo, a, Some(4), None, None),
                task(6, Todo, a, None, Some(100), None),       // loose in area Home
                task(7, Todo, Start::Later, Some(2), None, None), // someday to-do in anytime project
                task(8, Project, Start::Later, None, Some(100), None), // someday project in Home
                task(9, Heading, a, Some(2), None, None),
                task(10, Todo, a, Some(2), None, Some(9)),
            ],
            vec![Area { id: 100, title: "Home".into(), index: 0, uid: "100".into() }],
        )
    }

    #[test]
    fn anytime_groups_loose_projects_areas() {
        let world = world();
        let members = list_tasks(&world, ListId::Anytime, &ctx());
        let sections = grouped_sections(&world, ListId::Anytime, members, &ctx());
        assert_eq!(
            shape(&sections),
            [
                ("".to_string(), vec![1]),
                ("T2".to_string(), vec![3, 10]),
                ("Home".to_string(), vec![6]),
                ("T4".to_string(), vec![5]),
            ]
        );
        assert_eq!(sections[1].key, SectionKey::Project(2));
        assert_eq!(sections[2].key, SectionKey::Area(100));
    }

    #[test]
    fn someday_shows_projects_as_rows_and_groups_todos() {
        let world = world();
        let members = list_tasks(&world, ListId::Someday, &ctx());
        let sections = grouped_sections(&world, ListId::Someday, members, &ctx());
        assert_eq!(
            shape(&sections),
            [("T2".to_string(), vec![7]), ("Home".to_string(), vec![8])],
            "someday project 8 is a row in its area; someday to-do 7 sits under its project"
        );
    }

    #[test]
    fn project_view_groups_by_heading() {
        let mut world = world();
        let mut empty_heading = task(11, Kind::Heading, Start::Anytime, Some(2), None, None);
        empty_heading.index = 20;
        let mut done = task(12, Kind::Todo, Start::Anytime, Some(2), None, None);
        done.status = Status::Completed;
        done.stop_time = Some(-5);
        world = World::new(world.tasks.into_iter().chain([empty_heading, done]).collect(), world.areas);
        let sections = project_sections(&world, 2, &ctx());
        assert_eq!(
            shape(&sections),
            [("".to_string(), vec![3, 7]), ("T9".to_string(), vec![10]), ("T11".to_string(), vec![])]
        );
        assert_eq!(sections[1].key, SectionKey::Heading(9));
    }

    #[test]
    fn area_view_lists_todos_then_projects() {
        let world = world();
        let sections = area_sections(&world, 100, &ctx());
        assert_eq!(shape(&sections), [("".to_string(), vec![6]), ("".to_string(), vec![4, 8])]);
    }
}
