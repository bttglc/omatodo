//! The phone's API, checked without a phone: two "phones" over one folder in memory.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use omatodo_core::sync::storage::{MemStorage, Storage};
use omatodo_ffi::*;

/// The folder a phone picked, kept in memory.
struct Folder(MemStorage);

fn failed(e: std::io::Error) -> StorageError {
    match e.kind() {
        std::io::ErrorKind::NotFound => StorageError::NotFound,
        _ => StorageError::Failed { reason: e.to_string() },
    }
}

impl FolderStorage for Folder {
    fn list(&self, dir: String) -> Result<Vec<FolderEntry>, StorageError> {
        let entries = self.0.list(Path::new(&dir)).map_err(failed)?;
        Ok(entries.into_iter().map(|e| FolderEntry { name: e.name, is_dir: e.is_dir, modified_ms: e.modified_ms }).collect())
    }
    fn read(&self, path: String) -> Result<Vec<u8>, StorageError> {
        self.0.read(Path::new(&path)).map_err(failed)
    }
    fn write(&self, path: String, bytes: Vec<u8>) -> Result<(), StorageError> {
        self.0.write(Path::new(&path), &bytes).map_err(failed)
    }
    fn make_dir(&self, dir: String) -> Result<(), StorageError> {
        self.0.make_dir(Path::new(&dir)).map_err(failed)
    }
    fn remove(&self, path: String) -> Result<(), StorageError> {
        self.0.remove(Path::new(&path)).map_err(failed)
    }
    fn remove_dir(&self, dir: String) -> Result<(), StorageError> {
        self.0.remove_dir(Path::new(&dir)).map_err(failed)
    }
    fn is_dir(&self, path: String) -> bool {
        self.0.is_dir(Path::new(&path))
    }
}

#[derive(Default)]
struct Safe(Mutex<Option<String>>);

impl KeySafe for Safe {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, secret: String) -> Result<(), StorageError> {
        *self.0.lock().unwrap() = Some(secret);
        Ok(())
    }
    fn forget(&self) -> Result<(), StorageError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

const MS: i64 = 1_791_792_000_000; // 2026-10-12 08:00 UTC

fn at(minutes: i64) -> Moment {
    Moment { ms: MS + minutes * 60_000, offset_minutes: 120 }
}

struct Phone {
    app: Arc<Omatodo>,
    _dir: tempfile::TempDir,
}

fn phone(folder: &Arc<Folder>) -> Phone {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db").to_string_lossy().into_owned();
    let data = dir.path().to_string_lossy().into_owned();
    let app = Omatodo::open(db, data, "phone-fingerprint".into(), folder.clone(), Arc::new(Safe::default())).unwrap();
    Phone { app, _dir: dir }
}

fn fresh() -> Phone {
    phone(&Arc::new(Folder(MemStorage::default())))
}

fn titles(app: &Omatodo, place: &str) -> Vec<String> {
    app.view(place.into(), at(0)).unwrap().rows.into_iter().filter(|r| r.kind == RowKind::Task).map(|r| r.title).collect()
}

#[test]
fn inbox_shows_what_was_added() {
    let p = fresh();
    assert!(matches!(p.app.add("Call mom".into(), "inbox".into(), None, at(0)).unwrap(), AddResult::Added { .. }));
    assert_eq!(titles(&p.app, "inbox"), ["Call mom"]);
    let places = p.app.places(at(0)).unwrap();
    let inbox = places.iter().find(|r| r.id == "inbox").unwrap();
    assert_eq!((inbox.title.as_str(), inbox.count), ("Inbox", 1));
    assert_eq!(p.app.view("inbox".into(), at(0)).unwrap().add_hint.as_deref(), Some("Add to Inbox"));
}

#[test]
fn today_rows_match_the_terminal_view() {
    let p = fresh();
    for line in ["Call mom", "Standup 9:30", "Pay rent by fri"] {
        p.app.add(line.into(), "today".into(), None, at(0)).unwrap();
    }
    // The terminal's own list builder over the same database, at the same moment.
    let store = omatodo_core::store::Store::open(&p._dir.path().join("omatodo.db")).unwrap();
    let world = omatodo_core::view::load_world(&store).unwrap();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
    let ctx = omatodo_core::domain::rules::Ctx { today, now: MS / 1000, log_cutoff: i64::MIN };
    let offset = chrono::FixedOffset::east_opt(7200).unwrap();
    let view = omatodo_core::view::View::build(
        omatodo_core::domain::sidebar::Place::List(omatodo_core::domain::task::ListId::Today),
        &world,
        &ctx,
        offset,
        "",
        None,
        &[],
    );
    let terminal: Vec<String> = view
        .rows
        .iter()
        .filter_map(|r| match r {
            omatodo_core::view::Row::Task(t, _) => Some(t.title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles(&p.app, "today"), terminal);
    let rows = p.app.view("today".into(), at(0)).unwrap().rows;
    let standup = rows.iter().find(|r| r.title == "Standup").unwrap();
    assert_eq!(standup.timed.as_deref(), Some("09:30"));
    assert!(rows.iter().find(|r| r.title == "Pay rent").unwrap().parts.iter().any(|d| matches!(d.kind, DetailKind::Due | DetailKind::Deadline)));
}

#[test]
fn spans_are_utf16() {
    let p = fresh();
    let line = "Café ☕ +Kitchen tomorrow";
    let preview = p.app.preview(line.into(), line.encode_utf16().count() as u32, "inbox".into(), at(0)).unwrap();
    let project = preview.spans.iter().find(|s| s.kind == "project").expect("the +Kitchen span");
    assert_eq!((project.start, project.end), (7, 15), "UTF-16 indices, as Kotlin counts them");
    assert!(preview.spans.iter().any(|s| s.kind == "schedule"));
    assert!(preview.help.starts_with("→"), "the meaning line: {}", preview.help);
}

#[test]
fn new_project_asks_then_adds() {
    let p = fresh();
    let line = "Plan trip +Holiday";
    assert_eq!(p.app.add(line.into(), "inbox".into(), None, at(0)).unwrap(), AddResult::Ask { question: "Create project \"Holiday\"?".into() });
    let AddResult::Added { destination, .. } = p.app.add(line.into(), "inbox".into(), Some(true), at(0)).unwrap() else { panic!() };
    assert_eq!(destination, "Holiday");
    assert!(p.app.places(at(0)).unwrap().iter().any(|r| r.title == "Holiday"));
}

#[test]
fn complete_then_undo() {
    let p = fresh();
    let AddResult::Added { id, .. } = p.app.add("Call mom".into(), "today".into(), None, at(0)).unwrap() else { panic!() };
    assert_eq!(p.app.set_done(id, true, false, at(1)).unwrap(), DoneResult::Done);
    let row = p.app.view("today".into(), at(1)).unwrap().rows.into_iter().find(|r| r.id == id).unwrap();
    assert!(row.done, "a completed to-do stays in Today, ticked, until it is logged");
    assert!(p.app.undo(at(2)).unwrap());
    let row = p.app.view("today".into(), at(2)).unwrap().rows.into_iter().find(|r| r.id == id).unwrap();
    assert!(!row.done);
    assert!(p.app.undo(at(3)).unwrap(), "the add is undone too");
    assert!(titles(&p.app, "today").is_empty());
    assert!(!p.app.undo(at(4)).unwrap(), "nothing left to undo");
}

#[test]
fn two_phones_meet_in_a_folder() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let (a, b) = (phone(&folder), phone(&folder));
    assert!(!a.app.folder_has_sync());
    a.app.sync_start("correct horse battery".into(), "Pixel".into(), at(0)).unwrap();
    a.app.add("Buy milk".into(), "inbox".into(), None, at(1)).unwrap();
    a.app.sync_round(at(2)).unwrap();
    assert!(b.app.folder_has_sync());
    assert_eq!(b.app.sync_join("correct horse battery".into(), "Tablet".into(), at(3)).unwrap(), JoinOutcome::Ready);
    assert_eq!(titles(&b.app, "inbox"), ["Buy milk"]);
    assert_eq!(b.app.sync_setup(), SyncSetup::On { name: "Tablet".into() });
    let devices = b.app.sync_devices(at(4)).unwrap();
    assert!(devices.iter().any(|d| d.name == "Pixel"), "{devices:?}");
}

#[test]
fn actions_during_a_round_are_kept() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let a = phone(&folder);
    a.app.sync_start("correct horse battery".into(), "Pixel".into(), at(0)).unwrap();
    let app = a.app.clone();
    let rounds = std::thread::spawn(move || {
        for m in 0..20 {
            app.sync_round(at(1 + m)).unwrap();
        }
    });
    for n in 0..20 {
        a.app.add(format!("Item {n}"), "inbox".into(), None, at(1)).unwrap();
    }
    rounds.join().unwrap();
    a.app.sync_round(at(30)).unwrap();
    assert_eq!(titles(&a.app, "inbox").len(), 20);
    let b = phone(&folder);
    b.app.sync_join("correct horse battery".into(), "Tablet".into(), at(31)).unwrap();
    assert_eq!(titles(&b.app, "inbox").len(), 20, "every add went out, once");
}

#[test]
fn a_big_list_is_quick() {
    let p = fresh();
    for n in 0..1000 {
        p.app.add(format!("To-do {n}"), "anytime".into(), None, at(0)).unwrap();
    }
    let started = Instant::now();
    let screen = p.app.view("anytime".into(), at(1)).unwrap();
    let took = started.elapsed();
    assert_eq!(screen.rows.iter().filter(|r| r.kind == RowKind::Task).count(), 1000);
    if !cfg!(debug_assertions) {
        assert!(took.as_millis() < 50, "opening a list of 1,000 took {took:?}");
    }
}

#[test]
fn a_lost_key_still_opens_the_list() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db").to_string_lossy().into_owned();
    let data = dir.path().to_string_lossy().into_owned();
    {
        let app = Omatodo::open(db.clone(), data.clone(), "phone".into(), folder.clone(), Arc::new(Safe::default())).unwrap();
        app.sync_start("correct horse battery".into(), "Pixel".into(), at(0)).unwrap();
        app.add("Call mom".into(), "inbox".into(), None, at(1)).unwrap();
    }
    // The key store lost the key (a reset, a damaged file): the list must still open.
    let app = Omatodo::open(db, data, "phone".into(), folder, Arc::new(Safe::default())).expect("opens without its key");
    assert_eq!(titles(&app, "inbox"), ["Call mom"]);
    assert_eq!(app.sync_setup(), SyncSetup::KeyLost);
    assert_eq!(app.sync_round(at(2)).unwrap().problem, None, "no round runs without the key");
}

// ----- step 2: organizing -----

fn added(app: &Omatodo, line: &str, place: &str) -> i64 {
    match app.add(line.into(), place.into(), Some(true), at(0)).unwrap() {
        AddResult::Added { id, .. } => id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn detail_shows_everything() {
    let p = fresh();
    let id = added(&p.app, "Pay rent +Home tomorrow by fri #bills", "inbox");
    p.app.set_notes(id, "IBAN in the drawer".into(), at(1)).unwrap();
    let d = p.app.detail(id, at(1)).unwrap();
    assert_eq!((d.title.as_str(), d.notes.as_str(), d.place_title.as_str()), ("Pay rent", "IBAN in the drawer", "Home"));
    assert_eq!(d.tags, ["bills"]);
    assert!(d.when.starts_with("Tomorrow"), "{}", d.when);
    assert!(d.deadline.as_deref().is_some_and(|w| w.contains("Fri")), "{:?}", d.deadline);
}

#[test]
fn when_text_and_choices() {
    let p = fresh();
    let id = added(&p.app, "Dentist", "inbox");
    assert_eq!(p.app.when_preview("fri 9am".into(), at(0)).as_deref(), Some("Friday at 09:00"));
    assert_eq!(p.app.when_preview("blorp".into(), at(0)), None, "not understood: no meaning");
    p.app.set_when(vec![id], "tomorrow".into(), at(0)).unwrap();
    assert_eq!(titles(&p.app, "upcoming"), ["Dentist"]);
    p.app.set_when_choice(vec![id], WhenChoice::Today, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["Dentist"]);
    p.app.set_when_choice(vec![id], WhenChoice::Someday, at(0)).unwrap();
    assert_eq!(titles(&p.app, "someday"), ["Dentist"]);
    assert!(p.app.set_when(vec![id], "blorp".into(), at(0)).is_err(), "a line it can't read changes nothing");
    p.app.set_deadline(vec![id], Some("fri".into()), at(0)).unwrap();
    assert!(p.app.detail(id, at(0)).unwrap().deadline.is_some());
    p.app.set_deadline(vec![id], None, at(0)).unwrap();
    assert!(p.app.detail(id, at(0)).unwrap().deadline.is_none());
}

#[test]
fn move_and_trash_and_undo() {
    let p = fresh();
    added(&p.app, "Kitchen +Kitchen", "inbox"); // makes the project
    let id = added(&p.app, "Buy tiles", "inbox");
    let target = p.app.move_targets(false, at(0)).unwrap().into_iter().find(|t| t.label == "Kitchen").unwrap();
    p.app.move_to(vec![id], target.destination.clone(), at(0)).unwrap();
    assert_eq!(p.app.detail(id, at(0)).unwrap().place_title, "Kitchen");
    p.app.trash(vec![id], at(0)).unwrap();
    assert_eq!(titles(&p.app, "trash"), ["Buy tiles"]);
    assert!(p.app.undo(at(1)).unwrap());
    assert!(titles(&p.app, "trash").is_empty());
}

#[test]
fn every_action_undoes() {
    let p = fresh();
    let id = added(&p.app, "Call mom", "today");
    let before = p.app.detail(id, at(0)).unwrap();
    type Act = Box<dyn Fn(&Omatodo)>;
    let actions: Vec<(&str, Act)> = vec![
        ("title", Box::new(move |a: &Omatodo| a.set_title(id, "Call dad".into(), at(0)).unwrap())),
        ("notes", Box::new(move |a: &Omatodo| a.set_notes(id, "about Sunday".into(), at(0)).unwrap())),
        ("when", Box::new(move |a: &Omatodo| a.set_when(vec![id], "someday".into(), at(0)).unwrap())),
        ("tags", Box::new(move |a: &Omatodo| a.set_tags(vec![id], vec!["calls".into()], at(0)).unwrap())),
        ("deadline", Box::new(move |a: &Omatodo| a.set_deadline(vec![id], Some("fri".into()), at(0)).unwrap())),
        ("trash", Box::new(move |a: &Omatodo| a.trash(vec![id], at(0)).unwrap())),
    ];
    for (name, act) in actions {
        act(&p.app);
        assert!(p.app.undo(at(1)).unwrap(), "{name} can be undone");
        assert_eq!(p.app.detail(id, at(1)).unwrap(), before, "{name} undone exactly");
    }
}

#[test]
fn dropped_between_rows_lands_there() {
    let p = fresh();
    let first = added(&p.app, "First", "today");
    added(&p.app, "Third", "today");
    p.app.insert("Second".into(), "today".into(), Insert::After { id: first }, Some(true), None, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["First", "Second", "Third"]);
    p.app.insert("Zero".into(), "today".into(), Insert::Top, Some(true), None, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today")[0], "Zero");
    // Under a heading in a project.
    added(&p.app, "Kitchen +Kitchen", "inbox");
    let kitchen = p.app.places(at(0)).unwrap().into_iter().find(|r| r.title == "Kitchen").unwrap().id;
    let heading = p.app.add_heading(kitchen.clone(), "Buy".into(), at(0)).unwrap();
    p.app.insert("Tiles".into(), kitchen.clone(), Insert::Heading { id: heading }, Some(true), None, at(0)).unwrap();
    let rows = p.app.view(kitchen, at(0)).unwrap().rows;
    let buy = rows.iter().position(|r| r.title == "Buy").unwrap();
    assert_eq!(rows[buy + 1].title, "Tiles", "{rows:?}");
}

#[test]
fn reorder_keeps_the_order() {
    let p = fresh();
    let ids: Vec<i64> = ["A", "B", "C"].iter().map(|t| added(&p.app, t, "today")).collect();
    p.app.reorder("today".into(), vec![ids[2], ids[0], ids[1]], at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["C", "A", "B"]);
}

#[test]
fn reschedule_moves_the_day() {
    let p = fresh();
    let id = added(&p.app, "Dentist tomorrow", "inbox");
    p.app.reschedule(id, "2026-10-15".into(), at(0)).unwrap();
    assert!(p.app.detail(id, at(0)).unwrap().when.contains("Thursday"), "{}", p.app.detail(id, at(0)).unwrap().when);
}

#[test]
fn search_lights_the_right_letters() {
    let p = fresh();
    added(&p.app, "Café ☕ with Léa", "inbox");
    let found = p.app.search("lea".into(), false, at(0)).unwrap();
    let row = found.iter().find(|r| r.label == "Café ☕ with Léa").expect("found despite the accent");
    let lit: Vec<u32> = row.lit.clone();
    assert_eq!(lit, [12, 13, 14], "UTF-16 positions of L, é, a");
    assert!(p.app.search("today".into(), false, at(0)).unwrap().iter().any(|r| r.label == "Today" && r.hint == "List"));
}

#[test]
fn notices_ring_once() {
    let p = fresh();
    let id = added(&p.app, "Call mom today 11:30", "inbox");
    let local = p.app.next_alarm(at(0)).unwrap().unwrap_or_else(|| panic!("a reminder waits: {:?}", p.app.detail(id, at(0)).unwrap()));
    // The local time, for the phone to place with its own time zone rules (a DST change between
    // now and then, or a flight, moves the moment; the reminder stays at 11:30 where the phone is).
    assert_eq!(local, "2026-10-12T11:30");
    let next = MS + 90 * 60_000; // 11:30 at UTC+2 is 09:30 UTC, 90 minutes after 08:00 UTC
    let rang = p.app.ring(Moment { ms: next + 1000, offset_minutes: 120 }).unwrap();
    assert_eq!(rang.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["Call mom"]);
    assert_eq!(rang[0].id, Some(id), "Done on the notification needs the to-do");
    assert!(p.app.ring(Moment { ms: next + 2000, offset_minutes: 120 }).unwrap().is_empty(), "once");
}

#[test]
fn home_shows_how_far_a_project_is() {
    let p = fresh();
    let first = added(&p.app, "Book flights +Holiday", "inbox");
    added(&p.app, "Pack +Holiday", "inbox");
    added(&p.app, "Visa +Holiday", "inbox");
    p.app.set_done(first, true, false, at(0)).unwrap();
    let holiday = p.app.places(at(0)).unwrap().into_iter().find(|r| r.title == "Holiday").expect("the project is listed");
    assert_eq!((holiday.done, holiday.count), (1, 2), "one of three done, two open");
}

#[test]
fn each_row_says_where_a_drop_below_it_goes() {
    let p = fresh();
    added(&p.app, "Kitchen +Kitchen", "inbox");
    let kitchen = p.app.places(at(0)).unwrap().into_iter().find(|r| r.title == "Kitchen").unwrap().id;
    let heading = p.app.add_heading(kitchen.clone(), "Buy".into(), at(0)).unwrap();
    let tiles = match p.app.insert("Tiles".into(), kitchen.clone(), Insert::Heading { id: heading }, Some(true), None, at(0)).unwrap() {
        AddResult::Added { id, .. } => id,
        other => panic!("{other:?}"),
    };
    let rows = p.app.view(kitchen, at(0)).unwrap().rows;
    let below = |title: &str| rows.iter().find(|r| r.title == title).unwrap().drop_below.clone();
    assert_eq!(below("Buy"), Insert::Heading { id: heading });
    assert_eq!(below("Tiles"), Insert::After { id: tiles });

    let dentist = added(&p.app, "Dentist tomorrow", "inbox");
    let rows = p.app.view("upcoming".into(), at(0)).unwrap().rows;
    let day = rows.iter().take_while(|r| r.id != dentist).last().expect("a day header above").drop_below.clone();
    assert_eq!(day, Insert::Day { day: "2026-10-13".into() });
}

#[test]
fn a_drop_joins_the_heading_or_day_it_lands_in() {
    let p = fresh();
    added(&p.app, "Kitchen +Kitchen", "inbox");
    let kitchen = p.app.places(at(0)).unwrap().into_iter().find(|r| r.title == "Kitchen").unwrap().id;
    let heading = p.app.add_heading(kitchen.clone(), "Buy".into(), at(0)).unwrap();
    let insert = |line: &str, place: &str, position: Insert| match p.app.insert(line.into(), place.into(), position, Some(true), None, at(0)).unwrap() {
        AddResult::Added { id, .. } => id,
        other => panic!("{other:?}"),
    };
    let tiles = insert("Tiles", &kitchen, Insert::Heading { id: heading });
    insert("Grout", &kitchen, Insert::After { id: tiles });
    insert("Paint", &kitchen, Insert::Heading { id: heading });
    let titles: Vec<String> = p.app.view(kitchen, at(0)).unwrap().rows.into_iter().map(|r| r.title).collect();
    let buy = titles.iter().position(|t| t == "Buy").unwrap();
    assert_eq!(titles[buy..], ["Buy", "Paint", "Tiles", "Grout"], "first under the heading, or after the row: {titles:?}");

    let dentist = added(&p.app, "Dentist tomorrow", "inbox");
    added(&p.app, "Haircut tomorrow", "inbox");
    let floss = insert("Floss", "upcoming", Insert::After { id: dentist });
    assert!(p.app.detail(floss, at(0)).unwrap().when.contains("Tomorrow"), "{}", p.app.detail(floss, at(0)).unwrap().when);
    let early = insert("Early", "upcoming", Insert::Day { day: "2026-10-13".into() });
    let day: Vec<i64> = p.app.view("upcoming".into(), at(0)).unwrap().rows.into_iter().filter(|r| r.kind == RowKind::Task).map(|r| r.id).collect();
    assert_eq!(day[..3], [early, dentist, floss]);
}

#[test]
fn the_bar_completes_all_and_one_undo_restores_them() {
    let p = fresh();
    let a = added(&p.app, "A", "today");
    let b = added(&p.app, "B", "today");
    p.app.complete(vec![a, b], at(0)).unwrap();
    assert!(p.app.detail(a, at(0)).unwrap().done && p.app.detail(b, at(0)).unwrap().done);
    p.app.undo(at(0)).unwrap();
    assert!(!p.app.detail(a, at(0)).unwrap().done && !p.app.detail(b, at(0)).unwrap().done);
}

#[test]
fn a_dragged_row_lands_where_it_was_dropped() {
    let p = fresh();
    let [a, b, c] = ["A", "B", "C"].map(|t| added(&p.app, t, "today"));
    p.app.move_row("today".into(), c, Insert::After { id: a }, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["A", "C", "B"]);
    p.app.move_row("today".into(), b, Insert::Top, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["B", "A", "C"]);
    p.app.move_row("today".into(), a, Insert::After { id: a }, at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["B", "A", "C"], "dropped where it was");
    p.app.undo(at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["A", "C", "B"], "one drag, one undo");

    let dentist = added(&p.app, "Dentist tomorrow", "inbox");
    let haircut = added(&p.app, "Haircut", "inbox");
    p.app.reschedule(haircut, "2026-10-15".into(), at(0)).unwrap();
    p.app.move_row("upcoming".into(), haircut, Insert::After { id: dentist }, at(0)).unwrap();
    assert!(p.app.detail(haircut, at(0)).unwrap().when.starts_with("Tomorrow"), "{}", p.app.detail(haircut, at(0)).unwrap().when);
    p.app.move_row("upcoming".into(), dentist, Insert::Day { day: "2026-10-15".into() }, at(0)).unwrap();
    assert!(p.app.detail(dentist, at(0)).unwrap().when.contains("Thursday"), "{}", p.app.detail(dentist, at(0)).unwrap().when);
    let _ = b;
}

#[test]
fn a_list_shows_only_a_tag_when_asked() {
    let p = fresh();
    let errand = added(&p.app, "Milk #errands", "today");
    added(&p.app, "Call", "today");
    let tag = p.app.search("errands".into(), false, at(0)).unwrap().into_iter().find(|r| r.target.starts_with("tag:")).expect("the tag is found").target;
    let tag: i64 = tag.trim_start_matches("tag:").parse().unwrap();
    let screen = p.app.view_tagged("today".into(), Some(tag), at(0)).unwrap();
    assert_eq!(screen.rows.iter().filter(|r| r.kind == RowKind::Task).map(|r| r.id).collect::<Vec<_>>(), [errand]);
    assert_eq!(screen.tag.as_deref(), Some("errands"));
    assert_eq!(p.app.view_tagged("today".into(), None, at(0)).unwrap().rows.iter().filter(|r| r.kind == RowKind::Task).count(), 2);
}

#[test]
fn completed_lingers_a_moment_then_leaves_for_the_logbook() {
    let p = fresh();
    let id = added(&p.app, "Call", "today");
    p.app.set_done(id, true, false, at(0)).unwrap();
    let shown = |ms: i64, place: &str| p.app.view(place.into(), Moment { ms: MS + ms, offset_minutes: 120 }).unwrap().rows.iter().any(|r| r.id == id);
    assert!(shown(1_000, "today"), "still there a second later, done");
    assert!(!shown(10_000, "today"), "gone ten seconds later");
    assert!(shown(10_000, "logbook"));
}

fn ok_id(r: AddResult) -> i64 {
    match r {
        AddResult::Added { id, .. } => id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn projects_areas_headings_made_and_renamed() {
    let p = fresh();
    let house = p.app.add_area("Home".into(), at(0)).unwrap();
    let kitchen = p.app.add_project("Kitchen".into(), Some(house), at(0)).unwrap();
    let places = p.app.places(at(0)).unwrap();
    let k = places.iter().position(|r| r.id == format!("project:{kitchen}")).expect("listed");
    assert_eq!((places[k - 1].id.clone(), places[k].depth), (format!("area:{house}"), 1), "under its area");
    let heading = p.app.add_heading(format!("project:{kitchen}"), "Buy".into(), at(0)).unwrap();

    p.app.rename(format!("project:{kitchen}"), "Kitchen redo".into(), at(0)).unwrap();
    p.app.rename(format!("area:{house}"), "House".into(), at(0)).unwrap();
    p.app.rename(format!("heading:{heading}"), "Order".into(), at(0)).unwrap();
    let names: Vec<String> = p.app.places(at(0)).unwrap().into_iter().map(|r| r.title).collect();
    assert!(names.contains(&"Kitchen redo".to_string()) && names.contains(&"House".to_string()), "{names:?}");
    assert!(p.app.view(format!("project:{kitchen}"), at(0)).unwrap().rows.iter().any(|r| r.title == "Order"));

    p.app.delete_place(format!("heading:{heading}"), at(0)).unwrap();
    assert!(!p.app.view(format!("project:{kitchen}"), at(0)).unwrap().rows.iter().any(|r| r.title == "Order"));
    p.app.delete_place(format!("area:{house}"), at(0)).unwrap();
    let places = p.app.places(at(0)).unwrap();
    assert!(!places.iter().any(|r| r.id == format!("area:{house}")));
    assert!(!places.iter().any(|r| r.id == format!("project:{kitchen}")), "its project went to the Trash, as on the computer");
    assert_eq!(p.app.trash_count(at(0)).unwrap(), 1);
    p.app.undo(at(0)).unwrap();
    assert!(p.app.places(at(0)).unwrap().iter().any(|r| r.id == format!("area:{house}")), "undone");
}

#[test]
fn only_a_project_is_closed_as_one() {
    let p = fresh();
    let milk = added(&p.app, "Buy milk", "inbox");
    assert!(p.app.close_project(milk, false, true, at(0)).is_err(), "a to-do isn't a project");
    assert!(!p.app.detail(milk, at(0)).unwrap().done);
}

#[test]
fn closing_a_project_asks_and_undoes() {
    let p = fresh();
    let kitchen = p.app.add_project("Kitchen".into(), None, at(0)).unwrap();
    let tiles = ok_id(p.app.insert("Tiles".into(), format!("project:{kitchen}"), Insert::End, None, None, at(0)).unwrap());
    match p.app.close_project(kitchen, false, false, at(0)).unwrap() {
        DoneResult::Ask { question } => assert!(question.contains("Kitchen"), "{question}"),
        other => panic!("{other:?}"),
    }
    assert!(!p.app.detail(tiles, at(0)).unwrap().done, "asked first");
    assert_eq!(p.app.close_project(kitchen, false, true, at(0)).unwrap(), DoneResult::Done);
    assert!(p.app.detail(kitchen, at(0)).unwrap().done && p.app.detail(tiles, at(0)).unwrap().done);
    p.app.undo(at(0)).unwrap();
    assert!(!p.app.detail(kitchen, at(0)).unwrap().done && !p.app.detail(tiles, at(0)).unwrap().done, "one undo");
    assert_eq!(p.app.close_project(kitchen, true, true, at(0)).unwrap(), DoneResult::Done);
    assert!(p.app.detail(kitchen, at(0)).unwrap().done, "canceled counts as closed");
}

#[test]
fn checklist_add_tick_rename_remove_reorder() {
    let p = fresh();
    let id = added(&p.app, "Pack", "today");
    let passport = p.app.add_check(id, "Passport".into(), None, at(0)).unwrap();
    let charger = p.app.add_check(id, "Charger".into(), None, at(0)).unwrap();
    let socks = p.app.add_check(id, "Socks".into(), Some(passport), at(0)).unwrap();
    let list = |p: &Phone| p.app.detail(id, at(0)).unwrap().checklist.into_iter().map(|c| (c.title, c.done)).collect::<Vec<_>>();
    assert_eq!(list(&p), [("Passport".into(), false), ("Socks".into(), false), ("Charger".into(), false)]);
    p.app.set_check(passport, true, at(0)).unwrap();
    p.app.rename_check(charger, "Cable".into(), at(0)).unwrap();
    p.app.remove_check(socks, at(0)).unwrap();
    p.app.reorder_checks(id, vec![charger, passport], at(0)).unwrap();
    assert_eq!(list(&p), [("Cable".into(), false), ("Passport".into(), true)]);
    p.app.undo(at(0)).unwrap();
    assert_eq!(list(&p), [("Passport".into(), true), ("Cable".into(), false)], "one step back");
}

#[test]
fn checklist_changes_sync() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let (a, b) = (phone(&folder), phone(&folder));
    a.app.sync_start("correct horse battery".into(), "Pixel".into(), at(0)).unwrap();
    let id = added(&a.app, "Pack", "today");
    let passport = a.app.add_check(id, "Passport".into(), None, at(1)).unwrap();
    let socks = a.app.add_check(id, "Socks".into(), None, at(1)).unwrap();
    a.app.sync_round(at(2)).unwrap();
    b.app.sync_join("correct horse battery".into(), "Tablet".into(), at(3)).unwrap();
    let on_b = b.app.view("today".into(), at(4)).unwrap().rows.into_iter().find(|r| r.title == "Pack").unwrap().id;
    let items = b.app.detail(on_b, at(4)).unwrap().checklist;
    let (bp, bs) = (items[0].id, items[1].id);
    b.app.set_check(bp, true, at(5)).unwrap();
    b.app.remove_check(bs, at(5)).unwrap();
    b.app.sync_round(at(6)).unwrap();
    a.app.sync_round(at(7)).unwrap();
    let back: Vec<(String, bool)> = a.app.detail(id, at(8)).unwrap().checklist.into_iter().map(|c| (c.title, c.done)).collect();
    assert_eq!(back, [("Passport".to_string(), true)]);
    let _ = (passport, socks);
}

#[test]
fn repeat_shown_and_stopped() {
    let p = fresh();
    let id = added(&p.app, "Water plants", "today");
    assert_eq!(p.app.detail(id, at(0)).unwrap().repeat, None);
    p.app.set_repeat(id, "every monday".into(), at(0)).unwrap();
    let repeat = p.app.detail(id, at(0)).unwrap().repeat.expect("repeats");
    assert!(repeat.starts_with("Every"), "{repeat}");
    assert!(p.app.set_repeat(id, "every blue moon".into(), at(0)).is_err());
    p.app.set_repeat(id, String::new(), at(0)).unwrap();
    assert_eq!(p.app.detail(id, at(0)).unwrap().repeat, None, "stopped");
}

#[test]
fn settings_change_the_rules() {
    let p = fresh();
    let defaults = p.app.settings();
    assert_eq!((defaults.logbook, defaults.reminders, defaults.deadlines, defaults.deadline_time.as_str()), (LogbookChoice::Soon, true, true, "09:00"));
    let id = added(&p.app, "Call", "today");
    p.app.set_settings(PhoneSettings { logbook: LogbookChoice::Daily, ..defaults.clone() }).unwrap();
    p.app.set_done(id, true, false, at(0)).unwrap();
    assert!(p.app.view("today".into(), at(5)).unwrap().rows.iter().any(|r| r.id == id), "daily: stays until tomorrow");

    added(&p.app, "Dentist today 11:30", "inbox");
    assert!(p.app.next_alarm(at(0)).unwrap().is_some());
    p.app.set_settings(PhoneSettings { reminders: false, deadlines: false, ..p.app.settings() }).unwrap();
    assert_eq!(p.app.next_alarm(at(0)).unwrap(), None, "no notices: no alarm");

    p.app.set_settings(PhoneSettings { date_order: DayOrder::DayMonthYear, ..p.app.settings() }).unwrap();
    let due = added(&p.app, "Taxes", "inbox");
    assert!(p.app.set_deadline(vec![due], Some("3/11/2026".into()), at(0)).is_ok());
    let words = p.app.detail(due, at(0)).unwrap().deadline.unwrap();
    assert!(words.contains("Nov"), "3/11 is 3 November when days come first: {words}");
}

#[test]
fn put_back_and_empty_trash() {
    let p = fresh();
    let a = added(&p.app, "A", "today");
    let b = added(&p.app, "B", "today");
    p.app.trash(vec![a, b], at(0)).unwrap();
    assert_eq!(p.app.trash_count(at(0)).unwrap(), 2);
    p.app.put_back(vec![a], at(0)).unwrap();
    assert_eq!(titles(&p.app, "today"), ["A"]);
    assert_eq!(p.app.empty_trash(at(0)).unwrap(), 1);
    assert_eq!(p.app.trash_count(at(0)).unwrap(), 0);
}

#[test]
fn export_matches_the_computer() {
    let p = fresh();
    added(&p.app, "Call mom", "today");
    let markdown = p.app.export(ExportFormat::Markdown, at(0)).unwrap();
    assert!(markdown.contains("- [ ] Call mom"), "{markdown}");
    let json = p.app.export(ExportFormat::Json, at(0)).unwrap();
    assert!(json.trim_start().starts_with('{') && json.contains("Call mom"));
    let backup = p.app.backup(at(0)).unwrap();
    let head = std::fs::read(&backup).unwrap();
    assert!(head.starts_with(b"SQLite format 3"), "a whole database at {backup}");
}

#[test]
fn a_project_dragged_on_home_lands_there() {
    let p = fresh();
    let house = p.app.add_area("House".into(), at(0)).unwrap();
    let a = p.app.add_project("A".into(), Some(house), at(0)).unwrap();
    let b = p.app.add_project("B".into(), Some(house), at(0)).unwrap();
    let loose = p.app.add_project("Loose".into(), None, at(0)).unwrap();
    let order = |p: &Phone| {
        p.app.places(at(0)).unwrap().into_iter().filter(|r| r.id.starts_with("project:") || r.id.starts_with("area:")).map(|r| (r.title, r.area)).collect::<Vec<_>>()
    };
    assert_eq!(order(&p), [("Loose".into(), None), ("House".into(), Some(house)), ("A".into(), Some(house)), ("B".into(), Some(house))]);
    p.app.place_project(b, Some(house), None, at(0)).unwrap();
    p.app.place_project(loose, Some(house), Some(b), at(0)).unwrap();
    assert_eq!(order(&p), [("House".into(), Some(house)), ("B".into(), Some(house)), ("Loose".into(), Some(house)), ("A".into(), Some(house))]);
    p.app.place_project(a, None, None, at(0)).unwrap();
    assert_eq!(order(&p)[0], ("A".into(), None));
    p.app.undo(at(0)).unwrap();
    assert_eq!(order(&p).last().cloned(), Some(("A".into(), Some(house))), "one undo");
}

#[test]
fn repeat_words_say_what_they_mean() {
    let p = fresh();
    assert!(p.app.repeat_preview("every 2 weeks".into()).unwrap().starts_with("Every 2 weeks"));
    assert!(p.app.repeat_preview("3 days after".into()).is_some() || p.app.repeat_preview("after 3 days".into()).is_some());
    assert_eq!(p.app.repeat_preview("every blue moon".into()), None);
}

#[test]
fn a_date_in_the_other_order_points_to_the_phones_settings() {
    let p = fresh();
    let id = added(&p.app, "Taxes", "inbox");
    let reason = match p.app.set_deadline(vec![id], Some("3/11/2026".into()), at(0)) {
        Err(OmatodoError::Failed { reason }) => reason,
        other => panic!("{other:?}"),
    };
    assert!(reason.contains("Settings › Dates typed as") && !reason.contains("config.toml"), "{reason}");
    let help = p.app.preview("Taxes by 3/11/2026".into(), 18, "inbox".into(), at(0)).unwrap().help;
    assert!(!help.contains("config.toml"), "{help}");
}

#[test]
fn a_heading_lands_where_it_was_dropped() {
    let p = fresh();
    let kitchen = format!("project:{}", p.app.add_project("Kitchen".into(), None, at(0)).unwrap());
    let buy = p.app.add_heading(kitchen.clone(), "Buy".into(), at(0)).unwrap();
    let build = p.app.add_heading(kitchen.clone(), "Build".into(), at(0)).unwrap();
    let tiles = ok_id(p.app.insert("Tiles".into(), kitchen.clone(), Insert::Heading { id: buy }, Some(true), None, at(0)).unwrap());
    let headings = |p: &Phone| {
        p.app.view(kitchen.clone(), at(0)).unwrap().rows.into_iter().filter(|r| r.kind == RowKind::Header && !r.title.is_empty()).map(|r| r.title).collect::<Vec<_>>()
    };
    p.app.add_heading_at(kitchen.clone(), "Plan".into(), Insert::Top, at(0)).unwrap();
    p.app.add_heading_at(kitchen.clone(), "Order".into(), Insert::After { id: tiles }, at(0)).unwrap();
    p.app.add_heading_at(kitchen.clone(), "Clean".into(), Insert::Heading { id: build }, at(0)).unwrap();
    assert_eq!(headings(&p), ["Plan", "Buy", "Order", "Build", "Clean"]);
    p.app.undo(at(0)).unwrap();
    assert_eq!(headings(&p), ["Plan", "Buy", "Order", "Build"], "one undo step");
}

#[test]
fn a_projects_reminder_rings() {
    let p = fresh();
    let project = p.app.add_project("Move house".into(), None, at(0)).unwrap();
    p.app.set_when(vec![project], "today 11:30".into(), at(0)).unwrap();
    assert!(p.app.detail(project, at(0)).unwrap().when.contains("11:30"), "{}", p.app.detail(project, at(0)).unwrap().when);
    let rang = p.app.ring(at(91)).unwrap();
    assert_eq!(rang.iter().map(|n| (n.title.as_str(), n.id)).collect::<Vec<_>>(), [("Move house", Some(project))]);
}

#[test]
fn a_new_passphrase_needs_ten_characters() {
    assert!(passphrase_problem("short".into()).is_some_and(|p| p.contains("10 characters")));
    assert_eq!(passphrase_problem("correct horse battery".into()), None);
    let p = fresh();
    assert!(p.app.sync_start("short".into(), "Pixel".into(), at(0)).is_err());
}

/// The repeating to-do's own row (in Upcoming, under Repeating).
fn repeating_row(app: &Omatodo, title: &str) -> i64 {
    let rows = app.view("upcoming".into(), at(0)).unwrap().rows;
    let start = rows.iter().position(|r| r.kind == RowKind::Header && r.title == "Repeating").expect("a Repeating section");
    rows[start..].iter().find(|r| r.title == title).expect("its repeating row").id
}

#[test]
fn a_selection_follows_the_computers_rules() {
    let p = fresh();
    added(&p.app, "Pay rent every monday", "inbox");
    let rent = repeating_row(&p.app, "Pay rent");
    // Trashing a repeating to-do's own row stops it repeating, as on the computer; nothing is
    // left hidden in the Trash.
    p.app.trash(vec![rent], at(0)).unwrap();
    assert!(p.app.detail(rent, at(0)).is_err(), "the repeat is gone, not trashed out of sight");
    assert_eq!(p.app.trash_count(at(0)).unwrap(), 0);
    // When for a selection leaves a repeating row as it is (its next date is the rule's).
    added(&p.app, "Water plants every friday", "inbox");
    let water = repeating_row(&p.app, "Water plants");
    let milk = added(&p.app, "Buy milk", "inbox");
    let before = p.app.detail(water, at(0)).unwrap().when;
    p.app.set_when_choice(vec![water, milk], WhenChoice::Today, at(0)).unwrap();
    assert_eq!(p.app.detail(water, at(0)).unwrap().when, before);
    assert_eq!(p.app.detail(milk, at(0)).unwrap().when, "Today");
}

#[test]
fn a_to_do_added_in_a_list_narrowed_to_a_tag_stays_in_view() {
    let p = fresh();
    added(&p.app, "Stamps #errand", "anytime");
    let tag = p.app.search("errand".into(), false, at(0)).unwrap().into_iter().find_map(|r| r.target.strip_prefix("tag:").and_then(|t| t.parse::<i64>().ok())).expect("the tag");
    p.app.insert("Bread".into(), "anytime".into(), Insert::End, Some(true), Some(tag), at(0)).unwrap();
    let shown: Vec<String> = p.app.view_tagged("anytime".into(), Some(tag), at(0)).unwrap().rows.into_iter().filter(|r| r.kind == RowKind::Task).map(|r| r.title).collect();
    assert!(shown.contains(&"Bread".to_string()), "{shown:?}");
}

#[test]
fn one_refresh_brings_everything_a_screen_shows() {
    let p = fresh();
    added(&p.app, "Call mom today 11:30", "inbox");
    added(&p.app, "Buy milk", "anytime");
    let r = p.app.refresh("anytime".into(), None, at(0)).unwrap();
    assert_eq!(r.screen, p.app.view("anytime".into(), at(0)).unwrap());
    assert_eq!(r.today, p.app.view("today".into(), at(0)).unwrap());
    assert_eq!(r.places, p.app.places(at(0)).unwrap());
    assert_eq!(r.next_alarm, p.app.next_alarm(at(0)).unwrap());
    assert_eq!((r.palettes, r.sync), (p.app.palettes(), p.app.sync_setup()));
    let gone = p.app.refresh("project:999".into(), None, at(0)).unwrap();
    assert_eq!(gone.screen.place, "today", "a place that's gone shows Today");
}

#[test]
fn a_new_key_on_one_phone_asks_the_other_for_the_new_passphrase() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let (a, b) = (phone(&folder), phone(&folder));
    a.app.sync_start("correct horse battery".into(), "Pixel".into(), at(0)).unwrap();
    assert_eq!(b.app.sync_join("correct horse battery".into(), "Tablet".into(), at(1)).unwrap(), JoinOutcome::Ready);
    added(&b.app, "From the tablet", "inbox");
    a.app.sync_new_key("a brand new passphrase".into(), at(2)).unwrap();
    let report = b.app.sync_round(at(3)).unwrap();
    let question = report.question.expect("asked");
    assert!(question.text.contains("changed this folder's key"), "{}", question.text);
    assert_eq!(question.choices[0].key, "p");
    assert!(b.app.sync_rejoin("correct horse battery".into(), at(4)).is_err(), "the old passphrase opens nothing");
    b.app.sync_rejoin("a brand new passphrase".into(), at(5)).unwrap();
    a.app.sync_round(at(6)).unwrap();
    assert!(titles(&a.app, "inbox").contains(&"From the tablet".to_string()));
}

fn row(app: &Omatodo, place: &str, title: &str) -> RowView {
    app.view(place.into(), at(0)).unwrap().rows.into_iter().find(|r| r.title == title).unwrap_or_else(|| panic!("no {title} in {place}"))
}

fn part_kinds(row: &RowView) -> Vec<DetailKind> {
    row.parts.iter().map(|p| p.kind).collect()
}

#[test]
fn row_parts_say_what_the_terminal_says() {
    let p = fresh();
    added(&p.app, "Pay rent by today #bills", "anytime");
    let r = row(&p.app, "anytime", "Pay rent");
    assert_eq!(part_kinds(&r), [DetailKind::Tags, DetailKind::Due]);
    assert_eq!((r.parts[0].text.as_str(), r.parts[1].text.as_str()), ("#bills", "today"));
    assert_eq!(r.timed, None);
}

#[test]
fn appointment_time_comes_first() {
    let p = fresh();
    added(&p.app, "Standup today 9:30", "inbox");
    let r = row(&p.app, "today", "Standup");
    assert_eq!(r.timed.as_deref(), Some("09:30"));
    assert!(!part_kinds(&r).contains(&DetailKind::Reminder));
}

#[test]
fn row_flags() {
    let p = fresh();
    let id = added(&p.app, "Read today", "inbox");
    p.app.set_notes(id, " ".into(), at(0)).unwrap();
    let r = row(&p.app, "anytime", "Read");
    assert!(r.today && r.notes && !r.canceled, "any notes, as on the terminal");
    assert!(!row(&p.app, "today", "Read").today, "no star in Today itself");
    let project = p.app.add_project("Garden".into(), None, at(0)).unwrap();
    p.app.close_project(project, true, true, at(0)).unwrap();
    // Logged the next day (the default Logbook timing).
    let r = p.app.view("logbook".into(), at(24 * 60)).unwrap().rows.into_iter().find(|r| r.title == "Garden").unwrap();
    assert!(r.canceled && r.done);
}

#[test]
fn header_kinds() {
    let p = fresh();
    let area = p.app.add_area("Home".into(), at(0)).unwrap();
    let project = p.app.add_project("Kitchen".into(), Some(area), at(0)).unwrap();
    added(&p.app, "Tiles +Kitchen", "inbox");
    added(&p.app, "Paint %Home", "inbox");
    let rows = p.app.view("anytime".into(), at(0)).unwrap().rows;
    let header = |title: &str| rows.iter().find(|r| r.kind == RowKind::Header && r.title == title).unwrap_or_else(|| panic!("{title}: {rows:?}")).header.clone();
    assert_eq!(header("Kitchen"), HeaderKind::Project { done: 0, total: 1 });
    assert_eq!(header("Home"), HeaderKind::Area);
    p.app.add_heading(format!("project:{project}"), "Walls".into(), at(0)).unwrap();
    let rows = p.app.view(format!("project:{project}"), at(0)).unwrap().rows;
    assert_eq!(rows.iter().find(|r| r.title == "Walls").unwrap().header, HeaderKind::Heading);
}

#[test]
fn project_row_carries_progress() {
    let p = fresh();
    let project = p.app.add_project("Garden".into(), None, at(0)).unwrap();
    p.app.set_when_choice(vec![project], WhenChoice::Today, at(0)).unwrap();
    let a = added(&p.app, "Seeds +Garden", "inbox");
    added(&p.app, "Soil +Garden", "inbox");
    p.app.set_done(a, true, true, at(0)).unwrap();
    assert_eq!(row(&p.app, "today", "Garden").progress, Some(Progress { done: 1, total: 2 }));
    added(&p.app, "Idea", "inbox");
    assert_eq!(row(&p.app, "inbox", "Idea").progress, None, "a to-do has none");
}

#[test]
fn palette_choice_reads_back() {
    let p = fresh();
    assert_eq!(p.app.palette_choice(), PaletteChoice::Follow);
    p.app.choose_palette(Some("nord".into())).unwrap();
    assert_eq!(p.app.palette_choice(), PaletteChoice::One { name: "nord".into() });
    p.app.choose_palette_pair("catppuccin-latte".into(), "tokyo-night".into()).unwrap();
    assert_eq!(p.app.palette_choice(), PaletteChoice::Pair { light: "catppuccin-latte".into(), dark: "tokyo-night".into() });
    p.app.choose_palette(None).unwrap();
    assert_eq!(p.app.palette_choice(), PaletteChoice::Follow);
}

#[test]
fn pair_without_palettes() {
    let p = fresh();
    p.app.choose_palette_pair("catppuccin-latte".into(), "tokyo-night".into()).unwrap();
    assert_eq!(p.app.palettes(), Palettes { light: None, dark: None }, "no computer's colors here: the plain ones");
}

#[test]
fn the_pair_comes_back() {
    let p = fresh();
    p.app.choose_palette_pair("catppuccin-latte".into(), "tokyo-night".into()).unwrap();
    p.app.choose_palette(Some("nord".into())).unwrap();
    p.app.start_palette_pair().unwrap();
    assert_eq!(p.app.palette_choice(), PaletteChoice::Pair { light: "catppuccin-latte".into(), dark: "tokyo-night".into() }, "the pair chosen before");
}

#[test]
fn builtin_arcticons_available_without_sync() {
    let p = fresh();
    assert_eq!(p.app.palette_names(), ["arcticons-dark", "arcticons-light"]);
    p.app.choose_palette(Some("arcticons-dark".into())).unwrap();
    let single = p.app.palettes();
    let dark = single.dark.as_ref().expect("arcticons-dark resolved");
    assert_eq!((dark.name.as_str(), dark.colors["background"].as_str(), dark.colors["accent"].as_str()), ("arcticons-dark", "#000000", "#ffffff"));
    assert_eq!(single.light, single.dark);

    p.app.start_palette_pair().unwrap();
    assert_eq!(p.app.palette_choice(), PaletteChoice::Pair { light: "arcticons-light".into(), dark: "arcticons-dark".into() });
    let pair = p.app.palettes();
    let light = pair.light.as_ref().expect("arcticons-light resolved");
    let dark = pair.dark.as_ref().expect("arcticons-dark resolved");
    assert_eq!((light.name.as_str(), light.colors["background"].as_str(), light.colors["accent"].as_str()), ("arcticons-light", "#ffffff", "#000000"));
    assert_eq!((dark.name.as_str(), dark.colors["background"].as_str(), dark.colors["accent"].as_str()), ("arcticons-dark", "#000000", "#ffffff"));
}

#[test]
fn an_empty_project_or_area_says_what_to_tap_not_what_to_press() {
    let p = fresh();
    let area = p.app.add_area("Home".into(), at(0)).unwrap();
    let project = p.app.add_project("Kitchen".into(), None, at(0)).unwrap();
    for (place, said) in [(format!("project:{project}"), "No to-dos yet — tap + to add one"), (format!("area:{area}"), "Nothing in this area yet — tap + to add a to-do")] {
        let rows = p.app.view(place.clone(), at(0)).unwrap().rows;
        let empty = rows.iter().find(|r| r.kind == RowKind::Empty).unwrap_or_else(|| panic!("{place}: an empty row"));
        assert_eq!(empty.title, said);
    }
}

#[test]
fn names_being_typed_are_offered_to_tap() {
    let p = fresh();
    p.app.add_project("Garden".into(), None, at(0)).unwrap();
    p.app.add_project("Gardening club".into(), None, at(0)).unwrap();
    let line = "Call +Gar";
    let preview = p.app.preview(line.into(), 9, "inbox".into(), at(0)).unwrap();
    let offered: Vec<_> = preview.choices.iter().map(|c| (c.label.as_str(), c.start, c.end, c.text.as_str())).collect();
    assert_eq!(offered, vec![("+Garden", 5, 9, "+Garden "), ("+Gardening club", 5, 9, "+Gardening club ")], "a tap puts the name in, then a space");
    assert_eq!(preview.help, "", "the names are the choices, not a line too");
}

#[test]
fn a_likely_typo_is_a_tap_away_and_names_no_key() {
    let p = fresh();
    p.app.add_project("Kitchen".into(), None, at(0)).unwrap();
    let line = "Buy +Kitchn paint";
    let preview = p.app.preview(line.into(), line.len() as u32, "inbox".into(), at(0)).unwrap();
    let choice = preview.choices.first().expect("did you mean Kitchen?");
    assert_eq!((choice.label.as_str(), choice.start, choice.end, choice.text.as_str()), ("did you mean Kitchen?", 4, 11, "+Kitchen"));
    assert!(!preview.help.contains("Tab") && !preview.help.contains("did you mean"), "said by the choice, not the line: {}", preview.help);
}

#[test]
fn an_edited_title_reads_as_a_new_line() {
    let p = fresh();
    p.app.add_project("Kitchen".into(), None, at(0)).unwrap();
    let AddResult::Added { id, .. } = p.app.add("Buy paint".into(), "inbox".into(), None, at(0)).unwrap() else { panic!() };
    let line = "Buy blue paint +Kitchen tomorrow 9am";
    let preview = p.app.edit_preview(id, line.into(), line.encode_utf16().count() as u32, at(1)).unwrap();
    assert!(preview.spans.iter().any(|s| s.kind == "project"));
    assert_eq!(preview.help, "→ Kitchen · Tomorrow at 09:00");
    assert_eq!(p.app.edit(id, line.into(), None, at(1)).unwrap(), EditResult::Done { title: "Buy blue paint".into() }, "the title it kept, for the field");
    let detail = p.app.detail(id, at(1)).unwrap();
    assert_eq!((detail.title.as_str(), detail.place_title.as_str(), detail.when.as_str()), ("Buy blue paint", "Kitchen", "Tomorrow at 09:00"));
    assert!(p.app.undo(at(2)).unwrap());
    let detail = p.app.detail(id, at(2)).unwrap();
    assert_eq!((detail.title.as_str(), detail.when.as_str()), ("Buy paint", ""), "one undo puts it all back");
}

#[test]
fn an_edited_title_naming_something_new_asks_first() {
    let p = fresh();
    let AddResult::Added { id, .. } = p.app.add("Plan trip".into(), "inbox".into(), None, at(0)).unwrap() else { panic!() };
    let line = "Plan trip +Holiday";
    assert_eq!(p.app.edit(id, line.into(), None, at(1)).unwrap(), EditResult::Ask { question: "Create project \"Holiday\"?".into() });
    assert_eq!(p.app.edit(id, line.into(), Some(true), at(1)).unwrap(), EditResult::Done { title: "Plan trip".into() });
    assert_eq!(p.app.detail(id, at(1)).unwrap().place_title, "Holiday");
}

#[test]
fn a_projects_title_has_no_line_preview() {
    let p = fresh();
    let kitchen = p.app.add_project("Kitchen".into(), None, at(0)).unwrap();
    let preview = p.app.edit_preview(kitchen, "Kitchen tomorrow".into(), 16, at(0)).unwrap();
    assert!(preview.spans.is_empty() && preview.help.is_empty() && preview.choices.is_empty());
}
