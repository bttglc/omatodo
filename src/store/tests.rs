use super::*;
use crate::domain::day::{from_text, Day};
use crate::domain::task::{Kind, Start, Status};
use crate::domain::when::{placement, When};

fn d(text: &str) -> Day {
    from_text(text).unwrap()
}

fn new(store: &Store, title: &str) -> i64 {
    store.insert(NewTask { title: title.to_string(), now: 100, ..NewTask::default() }).unwrap()
}

fn get(store: &Store, id: i64) -> Task {
    store.all_tasks().unwrap().into_iter().find(|t| t.id == id).unwrap()
}

#[test]
fn migrates_fresh_db_to_v1() {
    let store = Store::in_memory().unwrap();
    assert_eq!(store.schema_version().unwrap(), schema::LATEST);
    assert!(store.all_tasks().unwrap().is_empty());
}

#[test]
fn round_trips_all_fields() {
    let store = Store::in_memory().unwrap();
    let id = store
        .insert(NewTask {
            title: "Write spec".into(),
            start: Start::Later,
            start_date: Some(d("2026-10-12")),
            index: 7,
            today_index: -3,
            now: 100,
            ..NewTask::default()
        })
        .unwrap();
    store.update_notes(id, "line 1\nline 2 🙂", 200).unwrap();
    store.update_title(id, "Write the spec", 300).unwrap();
    let t = get(&store, id);
    assert_eq!(t.title, "Write the spec");
    assert_eq!(t.notes, "line 1\nline 2 🙂");
    assert_eq!(t.start, Start::Later);
    assert_eq!(t.start_date, Some(d("2026-10-12")));
    assert_eq!((t.index, t.today_index), (7, -3));
    assert_eq!((t.created, t.modified), (100, 300));
    assert_eq!(t.status, Status::Open);
    assert!(!t.trashed);
}

#[test]
fn set_status_manages_stop_time() {
    let store = Store::in_memory().unwrap();
    let id = new(&store, "a");
    store.set_status(id, Status::Completed, 500).unwrap();
    let t = get(&store, id);
    assert_eq!((t.status, t.stop_time), (Status::Completed, Some(500)));
    store.set_status(id, Status::Open, 600).unwrap();
    let t = get(&store, id);
    assert_eq!((t.status, t.stop_time, t.modified), (Status::Open, None, 600));
}

#[test]
fn today_top_placement() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-09");
    let a = new(&store, "a");
    let b = new(&store, "b");
    store.apply_placement(a, &placement(When::Today, today), 10).unwrap();
    store.apply_placement(b, &placement(When::Today, today), 20).unwrap();
    let (ta, tb) = (get(&store, a), get(&store, b));
    assert_eq!((ta.start, ta.start_date), (Start::Anytime, Some(today)));
    assert_eq!((tb.start, tb.start_date), (Start::Anytime, Some(today)));
    assert!(tb.today_index < ta.today_index, "later placement goes on top");
    store.apply_placement(a, &placement(When::Someday, today), 30).unwrap();
    let ta = get(&store, a);
    assert_eq!((ta.start, ta.start_date), (Start::Later, None));
}

#[test]
fn reorder_assigns_spaced_indexes() {
    let store = Store::in_memory().unwrap();
    let ids: Vec<i64> = ["a", "b", "c"].iter().map(|t| new(&store, t)).collect();
    store.reorder(&[ids[2], ids[0], ids[1]], OrderField::Index).unwrap();
    assert_eq!(get(&store, ids[2]).index, 0);
    assert_eq!(get(&store, ids[0]).index, 10);
    assert_eq!(get(&store, ids[1]).index, 20);
    store.reorder(&[ids[1], ids[0]], OrderField::TodayIndex).unwrap();
    assert_eq!((get(&store, ids[1]).today_index, get(&store, ids[0]).today_index), (0, 10));
}

#[test]
fn promote_due_moves_later_to_today_top() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-09");
    let existing = new(&store, "already today");
    store.apply_placement(existing, &placement(When::Today, today), 1).unwrap();
    let due_late = new(&store, "due today");
    store.apply_placement(due_late, &placement(When::Date(d("2026-10-10")), d("2026-10-01")), 1).unwrap();
    let due_early = new(&store, "overdue");
    store.apply_placement(due_early, &placement(When::Date(d("2026-10-05")), d("2026-10-01")), 1).unwrap();
    let future = new(&store, "future");
    store.apply_placement(future, &placement(When::Date(d("2026-10-20")), today), 1).unwrap();

    assert_eq!(store.promote_due(d("2026-10-10"), 50).unwrap(), 2);
    let (e, l, x, f) = (get(&store, existing), get(&store, due_late), get(&store, due_early), get(&store, future));
    assert_eq!((l.start, x.start, f.start), (Start::Anytime, Start::Anytime, Start::Later));
    assert_eq!(l.start_date, Some(d("2026-10-10")), "date is kept");
    assert!(x.today_index < l.today_index && l.today_index < e.today_index);
    assert_eq!(store.promote_due(d("2026-10-10"), 60).unwrap(), 0);
}

#[test]
fn empty_trash_deletes_only_trashed() {
    let store = Store::in_memory().unwrap();
    let keep = new(&store, "keep");
    let gone = new(&store, "gone");
    store.set_trashed(gone, true, 5).unwrap();
    assert!(get(&store, gone).trashed);
    assert_eq!(store.empty_trash().unwrap(), 1);
    let ids: Vec<i64> = store.all_tasks().unwrap().iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![keep]);
}

#[test]
fn settings_round_trip() {
    let store = Store::in_memory().unwrap();
    assert_eq!(store.get_setting("manual_log_time").unwrap(), None);
    store.set_setting("manual_log_time", "123").unwrap();
    store.set_setting("manual_log_time", "456").unwrap();
    assert_eq!(store.get_setting("manual_log_time").unwrap(), Some("456".to_string()));
}

#[test]
fn refuses_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omagtd.db");
    drop(Store::open(&path).unwrap());
    rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
    let err = Store::open(&path).err().expect("must refuse").to_string();
    assert!(err.contains("newer omagtd"), "{err}");
}

#[test]
fn file_store_persists_between_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omagtd.db");
    let id = new(&Store::open(&path).unwrap(), "persist me");
    assert_eq!(get(&Store::open(&path).unwrap(), id).title, "persist me");
}

fn new_kind(store: &Store, title: &str, kind: Kind, project: Option<i64>, area: Option<i64>, heading: Option<i64>) -> i64 {
    store
        .insert(NewTask { title: title.into(), kind, project, area, heading, start: Start::Anytime, now: 100, ..NewTask::default() })
        .unwrap()
}

#[test]
fn v1_database_upgrades_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v1.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE task (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '',
               status INTEGER NOT NULL DEFAULT 0, start INTEGER NOT NULL DEFAULT 0, start_date TEXT, evening INTEGER NOT NULL DEFAULT 0,
               idx INTEGER NOT NULL DEFAULT 0, today_idx INTEGER NOT NULL DEFAULT 0, stop_time INTEGER, trashed INTEGER NOT NULL DEFAULT 0,
               created INTEGER NOT NULL, modified INTEGER NOT NULL);
             CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO task (title, start, start_date, created, modified) VALUES ('old', 1, '2026-10-09', 1, 2);
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert!(store.schema_version().unwrap() >= 2);
    let t = store.all_tasks().unwrap().pop().unwrap();
    assert_eq!((t.title.as_str(), t.kind, t.start, t.start_date), ("old", Kind::Todo, Start::Anytime, Some(d("2026-10-09"))));
    assert_eq!((t.project, t.area, t.heading), (None, None, None));
}

#[test]
fn two_processes_upgrading_at_once_take_turns() {
    // After an update the app and the reminder timer can both open the old database together.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omagtd.db");
    Store::open(&path)
        .unwrap()
        .conn
        .execute_batch(
            "DROP TABLE holiday;
             DROP TABLE holiday_year;
             DROP INDEX task_template;
             ALTER TABLE task DROP COLUMN repeat_rule;
             ALTER TABLE task DROP COLUMN repeat_template_id;
             ALTER TABLE task DROP COLUMN reminder;
             ALTER TABLE task DROP COLUMN reminded_on;
             PRAGMA user_version = 3;",
        )
        .unwrap();
    let first = rusqlite::Connection::open(&path).unwrap();
    first.execute_batch("BEGIN IMMEDIATE").unwrap();
    first
        .execute_batch(
            "ALTER TABLE task ADD COLUMN repeat_rule TEXT;
             ALTER TABLE task ADD COLUMN repeat_template_id INTEGER;
             ALTER TABLE task ADD COLUMN reminder TEXT;
             ALTER TABLE task ADD COLUMN reminded_on TEXT;
             CREATE INDEX task_template ON task(repeat_template_id);
             PRAGMA user_version = 4;",
        )
        .unwrap();
    let second = std::thread::spawn({
        let path = path.clone();
        move || Store::open(&path).map(|s| s.schema_version().unwrap())
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    first.execute_batch("COMMIT").unwrap();
    assert_eq!(second.join().unwrap().map_err(|e| e.to_string()), Ok(super::schema::LATEST), "only the rest is applied");
}

#[test]
fn holidays_are_stored_by_year_and_read_by_range() {
    let store = Store::in_memory().unwrap();
    assert!(!store.has_holiday_year("IT", 2026).unwrap());
    let before = store.snapshot().unwrap();
    store.set_holidays("IT", 2026, &[(d("2026-01-01"), "Capodanno".into()), (d("2026-12-25"), "Natale".into())]).unwrap();
    store.set_holidays("IT", 2027, &[]).unwrap();
    assert!(store.has_holiday_year("IT", 2026).unwrap());
    assert!(store.has_holiday_year("IT", 2027).unwrap(), "a fetched year without holidays counts as fetched");
    assert_eq!(store.holidays_between("IT", d("2026-12-01"), d("2027-01-31")).unwrap(), [(d("2026-12-25"), "Natale".to_string())]);
    assert!(store.holidays_between("FR", d("2026-01-01"), d("2026-12-31")).unwrap().is_empty());
    store.set_holidays("IT", 2026, &[(d("2026-12-25"), "Natale".into())]).unwrap();
    assert_eq!(store.holidays_between("IT", d("2026-01-01"), d("2026-12-31")).unwrap().len(), 1, "a refetch replaces the year");
    store.restore(&before).unwrap();
    assert_eq!(store.holidays_between("IT", d("2026-01-01"), d("2026-12-31")).unwrap().len(), 1, "undo leaves fetched data alone");
}

#[test]
fn area_crud() {
    let store = Store::in_memory().unwrap();
    let home = store.insert_area("Home").unwrap();
    let work = store.insert_area("Work").unwrap();
    store.rename_area(home, "House").unwrap();
    let areas = store.all_areas().unwrap();
    assert_eq!(areas.iter().map(|a| (a.id, a.title.as_str())).collect::<Vec<_>>(), [(home, "House"), (work, "Work")]);
    assert!(areas[0].index < areas[1].index);
}

#[test]
fn move_keeps_one_container() {
    let store = Store::in_memory().unwrap();
    let area = store.insert_area("Home").unwrap();
    let project = new_kind(&store, "Kitchen", Kind::Project, None, Some(area), None);
    let heading = new_kind(&store, "Phase 1", Kind::Heading, Some(project), None, None);
    let todo = new(&store, "Buy paint");
    let at = |s: &Store| { let t = get(s, todo); (t.project, t.area, t.heading) };

    store.move_task(todo, Destination::Area(area), 1).unwrap();
    assert_eq!(at(&store), (None, Some(area), None));
    store.move_task(todo, Destination::Project(project), 2).unwrap();
    assert_eq!(at(&store), (Some(project), None, None));
    store.move_task(todo, Destination::Heading(heading), 3).unwrap();
    assert_eq!(at(&store), (Some(project), None, Some(heading)));
    store.move_task(todo, Destination::Inbox, 4).unwrap();
    assert_eq!(at(&store), (None, None, None));
    assert_eq!(get(&store, todo).start, Start::Inbox);

    store.move_task(project, Destination::NoArea, 5).unwrap();
    assert_eq!(get(&store, project).area, None);
}

#[test]
fn moving_out_of_inbox_makes_anytime() {
    let store = Store::in_memory().unwrap();
    let area = store.insert_area("Home").unwrap();
    let todo = new(&store, "Fix tap");
    assert_eq!(get(&store, todo).start, Start::Inbox);
    store.move_task(todo, Destination::Area(area), 1).unwrap();
    assert_eq!(get(&store, todo).start, Start::Anytime);
    let someday = new(&store, "Paint fence");
    store.apply_placement(someday, &crate::domain::when::placement(When::Someday, d("2026-10-09")), 1).unwrap();
    store.move_task(someday, Destination::Area(area), 2).unwrap();
    assert_eq!(get(&store, someday).start, Start::Later, "only Inbox items change start");
}

#[test]
fn complete_project_completes_open_children() {
    let store = Store::in_memory().unwrap();
    let project = new_kind(&store, "Trip", Kind::Project, None, None, None);
    let heading = new_kind(&store, "Before", Kind::Heading, Some(project), None, None);
    let a = new_kind(&store, "Book", Kind::Todo, Some(project), None, None);
    let b = new_kind(&store, "Pack", Kind::Todo, Some(project), None, Some(heading));
    let done = new_kind(&store, "Plan", Kind::Todo, Some(project), None, None);
    store.set_status(done, Status::Canceled, 50).unwrap();
    let other = new(&store, "Unrelated");

    let changed = store.set_status_with_children(project, Status::Completed, 100).unwrap();
    assert_eq!(changed, 2, "two open to-dos");
    for id in [project, heading, a, b] {
        assert_eq!((get(&store, id).status, get(&store, id).stop_time), (Status::Completed, Some(100)), "id {id}");
    }
    assert_eq!(get(&store, done).status, Status::Canceled, "already-closed child untouched");
    assert_eq!(get(&store, other).status, Status::Open);
}

#[test]
fn completing_a_project_leaves_its_repeat_templates_alone() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let project = new_kind(&store, "Garden", Kind::Project, None, None, None);
    let water = new_kind(&store, "Water", Kind::Todo, Some(project), None, None);
    store.set_repeat(water, Some(&rule("daily")), today, 1).unwrap();
    let template = get(&store, water).repeat_template.unwrap();
    assert_eq!(store.set_status_with_children(project, Status::Completed, 100).unwrap(), 1, "only the real to-do");
    assert_eq!(get(&store, template).status, Status::Open, "templates aren't to-dos; reopening resumes them");
}

#[test]
fn delete_area_trashes_contents() {
    let store = Store::in_memory().unwrap();
    let area = store.insert_area("Old job").unwrap();
    let project = new_kind(&store, "Report", Kind::Project, None, Some(area), None);
    let loose = new_kind(&store, "Return badge", Kind::Todo, None, Some(area), None);
    let keep = new(&store, "Keep me");
    store.delete_area(area, 7).unwrap();
    assert!(store.all_areas().unwrap().is_empty());
    for id in [project, loose] {
        let t = get(&store, id);
        assert!(t.trashed && t.area.is_none(), "id {id}");
    }
    assert!(!get(&store, keep).trashed);
}

#[test]
fn empty_trash_removes_project_children() {
    let store = Store::in_memory().unwrap();
    let project = new_kind(&store, "Scrap", Kind::Project, None, None, None);
    new_kind(&store, "Child", Kind::Todo, Some(project), None, None);
    new_kind(&store, "Heading", Kind::Heading, Some(project), None, None);
    let keep = new(&store, "Keep");
    store.set_trashed(project, true, 1).unwrap();
    assert_eq!(store.empty_trash().unwrap(), 3);
    assert_eq!(store.all_tasks().unwrap().iter().map(|t| t.id).collect::<Vec<_>>(), [keep]);
}

#[test]
fn tags_round_trip_and_create_on_demand() {
    let store = Store::in_memory().unwrap();
    let a = new(&store, "A");
    let b = new(&store, "B");
    store.set_task_tags(a, &["Errand".into(), " home ".into(), "errand".into(), "".into()]).unwrap();
    store.set_task_tags(b, &["Home".into()]).unwrap();
    let tags = store.all_tags().unwrap();
    assert_eq!(tags.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Errand", "home"], "case-insensitive dedupe");
    let links = store.task_tag_links().unwrap();
    assert_eq!(links.iter().filter(|(t, _)| *t == a).count(), 2);
    assert_eq!(links.iter().filter(|(t, _)| *t == b).count(), 1, "Home reuses the existing tag");
    store.set_task_tags(a, &[]).unwrap();
    assert_eq!(store.task_tag_links().unwrap().iter().filter(|(t, _)| *t == a).count(), 0);
}

#[test]
fn checklist_crud_and_order() {
    let store = Store::in_memory().unwrap();
    let task = new(&store, "Pack");
    let socks = store.add_checklist_item(task, "Socks").unwrap();
    let shirts = store.add_checklist_item(task, "Shirts").unwrap();
    let hat = store.add_checklist_item(task, "Hat").unwrap();
    store.set_checklist_done(shirts, true).unwrap();
    store.rename_checklist_item(hat, "Cap").unwrap();
    store.reorder_checklist(&[hat, socks, shirts]).unwrap();
    store.delete_checklist_item(socks).unwrap();
    let items = store.all_checklist_items().unwrap();
    assert_eq!(
        items.iter().map(|i| (i.title.as_str(), i.done, i.task_id)).collect::<Vec<_>>(),
        [("Cap", false, task), ("Shirts", true, task)]
    );
}

#[test]
fn deadline_round_trip() {
    let store = Store::in_memory().unwrap();
    let id = new(&store, "Taxes");
    store.set_deadline(id, Some(d("2026-10-15")), 1).unwrap();
    assert_eq!(get(&store, id).deadline, Some(d("2026-10-15")));
    store.suppress_deadline(id, 2).unwrap();
    assert_eq!(get(&store, id).deadline_suppressed, Some(d("2026-10-15")));
    store.set_deadline(id, Some(d("2026-10-20")), 3).unwrap();
    assert_eq!((get(&store, id).deadline, get(&store, id).deadline_suppressed), (Some(d("2026-10-20")), None), "a new deadline clears the suppression");
    store.set_deadline(id, None, 4).unwrap();
    assert_eq!(get(&store, id).deadline, None);
}

#[test]
fn empty_trash_removes_tags_and_checklists_of_deleted_tasks() {
    let store = Store::in_memory().unwrap();
    let id = new(&store, "Gone");
    store.set_task_tags(id, &["x".into()]).unwrap();
    store.add_checklist_item(id, "item").unwrap();
    store.set_trashed(id, true, 1).unwrap();
    store.empty_trash().unwrap();
    assert!(store.task_tag_links().unwrap().is_empty());
    assert!(store.all_checklist_items().unwrap().is_empty());
}

fn rule(text: &str) -> crate::domain::repeat::Rule {
    crate::domain::repeat::parse_rule(text).unwrap().unwrap()
}

fn instances_of(store: &Store, template: i64) -> Vec<Task> {
    store.all_tasks().unwrap().into_iter().filter(|t| t.repeat_template == Some(template)).collect()
}

#[test]
fn schedule_creates_one_instance_per_date() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let id = new(&store, "Water plants");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_repeat(id, Some(&rule("every 2 days")), today, 2).unwrap();
    let template = get(&store, id).repeat_template.expect("the to-do becomes an instance");
    let t = get(&store, template);
    assert_eq!((t.repeat_rule.as_deref(), t.start_date), (Some("every 2 days"), Some(d("2026-10-12"))));

    assert_eq!(store.run_repeats(today, 3).unwrap(), 0, "nothing due yet");
    assert_eq!(store.run_repeats(d("2026-10-12"), 4).unwrap(), 1);
    assert_eq!(store.run_repeats(d("2026-10-12"), 5).unwrap(), 0, "idempotent within the day");
    let made: Vec<_> = instances_of(&store, template).into_iter().filter(|t| t.id != id).collect();
    assert_eq!(made.len(), 1);
    assert_eq!((made[0].title.as_str(), made[0].start_date), ("Water plants", Some(d("2026-10-12"))));

    // A week away: missed occurrences are skipped; one instance for the latest due date.
    assert_eq!(store.run_repeats(d("2026-10-19"), 6).unwrap(), 1);
    let latest = instances_of(&store, template).into_iter().map(|t| t.start_date).max().flatten();
    assert_eq!(latest, Some(d("2026-10-18")));
    assert_eq!(get(&store, template).start_date, Some(d("2026-10-20")));
}

#[test]
fn monthly_repeats_keep_their_day_of_month() {
    // Rent on the 31st falls on Feb 28, then comes back to the 31st (not the 28th forever).
    let store = Store::in_memory().unwrap();
    let start = d("2026-01-31");
    let id = new(&store, "Pay rent");
    store.apply_placement(id, &placement(When::Today, start), 1).unwrap();
    store.set_repeat(id, Some(&rule("monthly")), start, 2).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    assert_eq!(get(&store, template).start_date, Some(d("2026-02-28")));
    store.run_repeats(d("2026-02-28"), 3).unwrap();
    assert_eq!(get(&store, template).start_date, Some(d("2026-03-31")));
}

#[test]
fn instances_copy_tags_checklist_and_container() {
    let store = Store::in_memory().unwrap();
    let area = store.insert_area("Home").unwrap();
    let id = new(&store, "Clean");
    store.move_task(id, Destination::Area(area), 1).unwrap();
    store.set_task_tags(id, &["chores".into()]).unwrap();
    let item = store.add_checklist_item(id, "Vacuum").unwrap();
    store.set_checklist_done(item, true).unwrap();
    store.set_repeat(id, Some(&rule("daily")), d("2026-10-10"), 2).unwrap();
    store.run_repeats(d("2026-10-11"), 3).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    let instance = instances_of(&store, template).into_iter().find(|t| t.id != id).unwrap();
    assert_eq!(instance.area, Some(area));
    let tags = store.task_tag_links().unwrap();
    assert!(tags.iter().any(|(t, _)| *t == instance.id));
    let items: Vec<_> = store.all_checklist_items().unwrap().into_iter().filter(|i| i.task_id == instance.id).collect();
    assert_eq!(items.iter().map(|i| (i.title.as_str(), i.done)).collect::<Vec<_>>(), [("Vacuum", false)]);
}

#[test]
fn after_completion_schedules_next() {
    let store = Store::in_memory().unwrap();
    let id = new(&store, "Haircut");
    store.set_repeat(id, Some(&rule("after 3 weeks")), d("2026-10-10"), 1).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    assert_eq!(get(&store, template).start_date, None, "no fixed schedule");
    assert_eq!(store.run_repeats(d("2026-12-01"), 2).unwrap(), 0);
    store.set_status(id, Status::Completed, 3).unwrap();
    let next = store.on_completed(id, d("2026-10-12"), 3).unwrap().expect("next instance");
    assert_eq!(get(&store, next).start_date, Some(d("2026-11-02")));
    assert_eq!(store.on_completed(id, d("2026-10-12"), 4).unwrap(), None, "an open instance already exists");
}

#[test]
fn stop_repeating_keeps_instances() {
    let store = Store::in_memory().unwrap();
    let id = new(&store, "Standup");
    store.set_repeat(id, Some(&rule("weekdays")), d("2026-10-10"), 1).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    store.set_repeat(id, None, d("2026-10-10"), 2).unwrap();
    assert!(store.all_tasks().unwrap().iter().all(|t| t.id != template), "template deleted");
    assert_eq!(get(&store, id).repeat_template, None);
    assert_eq!(get(&store, id).title, "Standup");
}

#[test]
fn due_reminders_once_per_day() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let id = new(&store, "Call mom");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_reminder(id, Some(chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap()), 2).unwrap();
    let at = |h, m| today.and_hms_opt(h, m, 0).unwrap();
    assert!(store.due_reminders(at(17, 59)).unwrap().is_empty());
    assert_eq!(store.due_reminders(at(18, 0)).unwrap().iter().map(|t| t.id).collect::<Vec<_>>(), [id]);
    store.mark_reminded(id, today).unwrap();
    assert!(store.due_reminders(at(19, 0)).unwrap().is_empty(), "only once");
    store.set_status(id, Status::Completed, 3).unwrap();
    store.set_reminder(id, Some(chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap()), 4).unwrap();
    assert!(store.due_reminders(at(21, 0)).unwrap().is_empty(), "done tasks don't remind");
}

#[test]
fn repeating_reminders_carry_to_each_instance() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let nine = chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap();
    let id = new(&store, "Standup");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_reminder(id, Some(nine), 2).unwrap();
    store.set_repeat(id, Some(&rule("daily")), today, 3).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    assert_eq!(get(&store, template).reminder, Some(nine), "the template keeps the time");

    let tomorrow = d("2026-10-11");
    store.run_repeats(tomorrow, 4).unwrap();
    let due: Vec<_> = store.due_reminders(tomorrow.and_time(nine)).unwrap();
    assert_eq!(due.iter().map(|t| (t.title.as_str(), t.repeat_template)).collect::<Vec<_>>(), [("Standup", Some(template))]);
}

#[test]
fn reminder_set_on_a_repeating_todo_applies_to_later_ones() {
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let id = new(&store, "Standup");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_repeat(id, Some(&rule("daily")), today, 2).unwrap();
    let half_past = chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap();
    store.set_reminder(id, Some(half_past), 3).unwrap();
    let template = get(&store, id).repeat_template.unwrap();
    assert_eq!(get(&store, template).reminder, Some(half_past));
    store.set_reminder(id, None, 4).unwrap();
    assert_eq!(get(&store, template).reminder, None, "clearing it stops later reminders too");
}

#[test]
fn a_reminder_goes_with_the_date() {
    // Reminders ring on the to-do's day; without a day (Anytime, Someday, Inbox) it could never ring.
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let id = new(&store, "Call mom");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_reminder(id, Some(chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap()), 2).unwrap();
    store.apply_placement(id, &placement(When::Date(d("2026-10-12")), today), 3).unwrap();
    assert!(get(&store, id).reminder.is_some(), "a new date keeps the time");
    store.apply_placement(id, &placement(When::Someday, today), 4).unwrap();
    assert_eq!(get(&store, id).reminder, None);
    store.apply_placement(id, &placement(When::Today, today), 5).unwrap();
    store.set_reminder(id, Some(chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap()), 6).unwrap();
    store.move_task(id, Destination::Inbox, 7).unwrap();
    assert_eq!(get(&store, id).reminder, None, "moving to the Inbox clears the date, and so the reminder");
}

#[test]
fn undo_never_resends_a_reminder() {
    // A sent notification can't be taken back, so restoring older rows keeps "already reminded".
    let store = Store::in_memory().unwrap();
    let today = d("2026-10-10");
    let id = new(&store, "Call mom");
    store.apply_placement(id, &placement(When::Today, today), 1).unwrap();
    store.set_reminder(id, Some(chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap()), 2).unwrap();
    let before = store.snapshot().unwrap();
    store.mark_reminded(id, today).unwrap();
    store.restore(&before).unwrap();
    assert_eq!(get(&store, id).reminded_on, Some(today));
    assert!(store.due_reminders(today.and_hms_opt(18, 5, 0).unwrap()).unwrap().is_empty());
    // The same holds for the daily deadline notice.
    let before = store.snapshot().unwrap();
    store.set_setting("deadline_notified_on", "2026-10-10").unwrap();
    store.restore(&before).unwrap();
    assert_eq!(store.get_setting("deadline_notified_on").unwrap().as_deref(), Some("2026-10-10"));
}

#[test]
fn snapshot_round_trip_restores_everything() {
    let store = Store::in_memory().unwrap();
    let area = store.insert_area("Home").unwrap();
    let id = new(&store, "Keep");
    store.set_task_tags(id, &["x".into()]).unwrap();
    store.add_checklist_item(id, "item").unwrap();
    store.set_setting("manual_log_time", "5").unwrap();
    let snapshot = store.snapshot().unwrap();
    let before = store.total_changes().unwrap();

    store.update_title(id, "Changed", 1).unwrap();
    store.delete_area(area, 2).unwrap();
    new(&store, "Extra");
    store.set_task_tags(id, &[]).unwrap();
    assert!(store.total_changes().unwrap() > before);

    store.restore(&snapshot).unwrap();
    assert_eq!(store.all_tasks().unwrap().iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Keep"]);
    assert_eq!(store.all_areas().unwrap().len(), 1);
    assert_eq!(store.task_tag_links().unwrap().len(), 1);
    assert_eq!(store.all_checklist_items().unwrap().len(), 1);
    assert_eq!(store.get_setting("manual_log_time").unwrap().as_deref(), Some("5"));
    let fresh = new(&store, "After");
    assert!(fresh > id, "ids are not reused after a restore");
}

#[test]
fn repeats_pause_while_their_project_is_closed() {
    let store = Store::in_memory().unwrap();
    let project = new_kind(&store, "Garden", Kind::Project, None, None, None);
    let id = new_kind(&store, "Water", Kind::Todo, Some(project), None, None);
    store.set_repeat(id, Some(&rule("daily")), d("2026-10-10"), 1).unwrap();
    store.set_trashed(project, true, 2).unwrap();
    assert_eq!(store.run_repeats(d("2026-10-12"), 3).unwrap(), 0, "trashed project");
    store.set_trashed(project, false, 4).unwrap();
    store.set_status(project, Status::Completed, 5).unwrap();
    assert_eq!(store.run_repeats(d("2026-10-13"), 6).unwrap(), 0, "completed project");
    store.set_status(project, Status::Open, 7).unwrap();
    assert_eq!(store.run_repeats(d("2026-10-14"), 8).unwrap(), 1, "resumes when the project is active again");
}

#[test]
fn concurrent_writer_waits_instead_of_failing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omagtd.db");
    let store = Store::open(&path).unwrap();
    let locker_path = path.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let locker = std::thread::spawn(move || {
        let conn = rusqlite::Connection::open(&locker_path).unwrap();
        conn.execute_batch("BEGIN IMMEDIATE; INSERT INTO setting (key, value) VALUES ('lock', '1');").unwrap();
        ready_tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        conn.execute_batch("COMMIT").unwrap();
    });
    ready_rx.recv().unwrap();
    // Another process (e.g. the reminder timer) is mid-write; we wait for it rather than error.
    store.set_setting("mine", "2").expect("waits for the lock");
    locker.join().unwrap();
    assert_eq!(store.get_setting("lock").unwrap().as_deref(), Some("1"));
}

#[test]
fn evening_marks_are_cleared_on_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omagtd.db");
    {
        let store = Store::open(&path).unwrap();
        store.insert(NewTask { title: "Read".into(), start: Start::Anytime, start_date: Some(d("2026-10-09")), now: 1, ..NewTask::default() }).unwrap();
        store.conn.execute_batch("UPDATE task SET evening = 1; PRAGMA user_version = 5;").unwrap();
    }
    let store = Store::open(&path).unwrap();
    let marked: i64 = store.conn.query_row("SELECT count(*) FROM task WHERE evening != 0", [], |r| r.get(0)).unwrap();
    assert_eq!(marked, 0, "This Evening is gone: its to-dos are plain Today to-dos");
}
