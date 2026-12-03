//! What a to-do's row says besides its title: its tags, checklist, repeat, reminder, deadline and
//! where it lives. Decided once here; the terminal and the phone each draw the parts their way.

use chrono::{FixedOffset, NaiveDate, NaiveTime};

use crate::domain::repeat;
use crate::domain::rules::{bucket, is_today, Bucket, Ctx};
use crate::domain::sections::SectionKey;
use crate::domain::sidebar::Place;
use crate::domain::task::{Kind, ListId, Status, Task};
use crate::domain::world::World;

/// What a part of a row's details is: each side picks its glyph and color by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailKind {
    /// `#a #b`
    Tags,
    /// `1/2` done
    Checklist,
    /// A repeat rule and its next day, or empty on a repeat's copy.
    Repeat,
    /// A reminder's time, when it isn't shown first as an appointment.
    Reminder,
    /// A deadline still ahead: "2 days left".
    Deadline,
    /// A deadline today or past: "today", "2 days ago".
    Due,
    /// Where the to-do lives (in flat lists) and the date its section doesn't show.
    Where,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub kind: DetailKind,
    pub text: String,
}

/// The parts of a to-do's row after its title, in order. A repeat rule ends them.
pub fn details(task: &Task, place: Place, key: &SectionKey, world: &World, ctx: &Ctx, offset: FixedOffset) -> Vec<Detail> {
    let mut parts = Vec::new();
    let mut push = |kind: DetailKind, text: String| {
        if !text.is_empty() || kind == DetailKind::Repeat {
            parts.push(Detail { kind, text });
        }
    };
    let task_tags = world.tags_of(task.id);
    if !task_tags.is_empty() {
        let mut text = String::new();
        for (i, t) in task_tags.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            text.push('#');
            text.push_str(&t.title);
        }
        push(DetailKind::Tags, text);
    }
    let checklist = world.checklist(task.id);
    if !checklist.is_empty() {
        let done = checklist.iter().filter(|i| i.done).count();
        push(DetailKind::Checklist, format!("{done}/{}", checklist.len()));
    }
    if let Some(rule) = task.repeat_rule.as_deref().and_then(|r| repeat::parse_rule(r).ok().flatten()) {
        let next = task.start_date.map(|d| format!(" · next {}", d.format("%a, %b %-d"))).unwrap_or_default();
        push(DetailKind::Repeat, format!("{}{next}", repeat::describe(&rule)));
        return parts;
    }
    if task.repeat_template.is_some() {
        push(DetailKind::Repeat, String::new());
    }
    if let Some(time) = task.reminder
        && task.status == Status::Open
        && appointment_time(task).is_none()
    {
        push(DetailKind::Reminder, time.format("%H:%M").to_string());
    }
    if let Some(deadline) = task.deadline
        && task.status == Status::Open
    {
        let kind = if deadline <= ctx.today { DetailKind::Due } else { DetailKind::Deadline };
        push(kind, relative_day(deadline, ctx.today));
    }
    push(DetailKind::Where, where_text(task, place, key, world, ctx, offset));
    parts
}

/// A to-do with notes carries the notes glyph (a project's notes are its subtitle instead).
pub fn shows_notes(task: &Task) -> bool {
    !task.notes.is_empty() && task.kind != Kind::Project
}

/// The time an open to-do with a day is set for, shown before its title.
pub fn appointment_time(task: &Task) -> Option<NaiveTime> {
    task.reminder.filter(|_| task.start_date.is_some() && task.status == Status::Open)
}

/// A to-do in Today shown in another list carries Today's star.
pub fn today_star(task: &Task, place: Place, ctx: &Ctx) -> bool {
    place != Place::List(ListId::Today) && is_today(task, ctx)
}

/// "today", "tomorrow", "3 days left", "2 days ago".
pub fn relative_day(day: NaiveDate, today: NaiveDate) -> String {
    match (day - today).num_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        n if n > 1 => format!("{n} days left"),
        n => format!("{} days ago", -n),
    }
}

/// Where the task lives (in flat lists), and the date the section doesn't show.
fn where_text(task: &Task, place: Place, key: &SectionKey, world: &World, ctx: &Ctx, offset: FixedOffset) -> String {
    let mut parts: Vec<String> = Vec::new();
    let flat = matches!(place, Place::List(ListId::Today | ListId::Upcoming | ListId::Logbook | ListId::Trash));
    if flat {
        let parent = world.project_of(task).map(|p| p.title.clone()).or_else(|| world.area_of(task).map(|a| a.title.clone()));
        parts.extend(parent);
    }
    let date = match place {
        Place::List(ListId::Logbook) => task
            .stop_time
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map(|t| t.with_timezone(&offset).format("%b %-d").to_string()),
        Place::List(ListId::Upcoming) if !matches!(key, SectionKey::Day(_)) => {
            task.start_date.map(|d| d.format("%a, %b %-d").to_string())
        }
        Place::List(ListId::Today) => task.start_date.filter(|d| *d < ctx.today).map(|d| d.format("%b %-d").to_string()),
        Place::Project(_) | Place::Area(_) if task.status == Status::Open => match bucket(task, ctx) {
            Bucket::Upcoming => task.start_date.map(|d| d.format("%a, %b %-d").to_string()),
            Bucket::Someday => Some("Someday".to_string()),
            _ => None,
        },
        _ => None,
    };
    parts.extend(date);
    parts.join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::area::Area;
    use crate::domain::day::from_text;
    use crate::domain::rules::Ctx;
    use crate::domain::sections::SectionKey;
    use crate::domain::sidebar::Place;
    use crate::domain::tag::{ChecklistItem, Tag};
    use crate::domain::task::{ListId, Start, Task};
    use crate::domain::world::World;
    use chrono::{FixedOffset, NaiveTime};

    fn ctx() -> Ctx {
        Ctx { today: from_text("2026-10-13").unwrap(), now: 0, log_cutoff: i64::MIN }
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn todo(id: i64) -> Task {
        Task::new_open(id, &format!("T{id}"))
    }

    fn kinds(parts: &[Detail]) -> Vec<DetailKind> {
        parts.iter().map(|p| p.kind).collect()
    }

    fn anytime() -> Place {
        Place::List(ListId::Anytime)
    }

    #[test]
    fn due_from_today() {
        let mut t = todo(1);
        t.deadline = Some(ctx().today);
        let world = World::new(vec![t.clone()], vec![]);
        let parts = details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(parts, vec![Detail { kind: DetailKind::Due, text: "today".into() }]);

        t.deadline = Some(from_text("2026-10-15").unwrap());
        let parts = details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(parts, vec![Detail { kind: DetailKind::Deadline, text: "2 days left".into() }]);
    }

    #[test]
    fn bell_only_without_appointment() {
        let mut t = todo(1);
        t.reminder = NaiveTime::from_hms_opt(18, 30, 0);
        let world = World::new(vec![t.clone()], vec![]);
        assert_eq!(appointment_time(&t), None);
        let parts = details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(parts, vec![Detail { kind: DetailKind::Reminder, text: "18:30".into() }]);

        t.start_date = Some(ctx().today);
        assert_eq!(appointment_time(&t), NaiveTime::from_hms_opt(18, 30, 0));
        assert!(details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc()).is_empty());
    }

    #[test]
    fn repeat_ends_the_parts() {
        let mut t = todo(1);
        t.repeat_rule = Some("every 2 days".into());
        t.deadline = Some(ctx().today);
        let world = World::new(vec![t.clone()], vec![]);
        let parts = details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(kinds(&parts), vec![DetailKind::Repeat]);
        assert!(parts[0].text.starts_with("Every 2 days"), "{parts:?}");
    }

    #[test]
    fn where_in_flat_lists() {
        let mut project = todo(10);
        project.kind = Kind::Project;
        project.title = "Kitchen".into();
        let mut t = todo(1);
        t.project = Some(10);
        let world = World::new(vec![project, t.clone()], vec![Area { id: 5, title: "Home".into(), index: 0, uid: "a".into() }]);
        let parts = details(&t, Place::List(ListId::Today), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(parts, vec![Detail { kind: DetailKind::Where, text: "Kitchen".into() }]);
        assert!(details(&t, Place::Project(10), &SectionKey::Plain, &world, &ctx(), utc()).is_empty());
    }

    #[test]
    fn star_outside_today() {
        let mut t = todo(1);
        t.start = Start::Anytime;
        t.start_date = Some(ctx().today);
        assert!(today_star(&t, anytime(), &ctx()));
        assert!(!today_star(&t, Place::List(ListId::Today), &ctx()));
        t.start_date = None;
        assert!(!today_star(&t, anytime(), &ctx()));
    }

    #[test]
    fn checklist_and_tags() {
        let t = todo(1);
        let tag = |id: i64, title: &str| Tag { id, title: title.into(), index: id, uid: title.into() };
        let item = |id: i64, done: bool| ChecklistItem { id, task_id: 1, title: format!("i{id}"), done, index: id, uid: format!("c{id}") };
        let world = World::new(vec![t.clone()], vec![])
            .with_tags(vec![tag(1, "a"), tag(2, "b")], vec![(1, 1), (1, 2)])
            .with_checklists(vec![item(1, true), item(2, false)]);
        let parts = details(&t, anytime(), &SectionKey::Plain, &world, &ctx(), utc());
        assert_eq!(
            parts,
            vec![Detail { kind: DetailKind::Tags, text: "#a #b".into() }, Detail { kind: DetailKind::Checklist, text: "1/2".into() }]
        );
    }

    #[test]
    fn notes_glyph_for_any_notes() {
        let mut t = todo(1);
        assert!(!shows_notes(&t));
        t.notes = "  ".into();
        assert!(shows_notes(&t), "the terminal shows the glyph for any notes");
        t.kind = Kind::Project;
        assert!(!shows_notes(&t), "a project's notes are its subtitle, not a glyph");
    }
}
