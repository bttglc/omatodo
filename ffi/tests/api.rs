//! The phone's API, checked without a phone: two "phones" over one folder in memory.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use omagtd_core::sync::storage::{MemStorage, Storage};
use omagtd_ffi::*;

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
        Ok(entries.into_iter().map(|e| FolderEntry { name: e.name, is_dir: e.is_dir }).collect())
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

const MS: i64 = 1_791_799_200_000; // 2026-10-12 08:00 UTC

fn at(minutes: i64) -> Moment {
    Moment { ms: MS + minutes * 60_000, offset_minutes: 120 }
}

struct Phone {
    app: Arc<Omagtd>,
    _dir: tempfile::TempDir,
}

fn phone(folder: &Arc<Folder>) -> Phone {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omagtd.db").to_string_lossy().into_owned();
    let data = dir.path().to_string_lossy().into_owned();
    let app = Omagtd::open(db, data, "phone-fingerprint".into(), folder.clone(), Arc::new(Safe::default())).unwrap();
    Phone { app, _dir: dir }
}

fn fresh() -> Phone {
    phone(&Arc::new(Folder(MemStorage::default())))
}

fn titles(app: &Omagtd, place: &str) -> Vec<String> {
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
    let store = omagtd_core::store::Store::open(&p._dir.path().join("omagtd.db")).unwrap();
    let world = omagtd_core::view::load_world(&store).unwrap();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
    let ctx = omagtd_core::domain::rules::Ctx { today, now: MS / 1000, log_cutoff: i64::MIN };
    let offset = chrono::FixedOffset::east_opt(7200).unwrap();
    let view = omagtd_core::view::View::build(
        omagtd_core::domain::sidebar::Place::List(omagtd_core::domain::task::ListId::Today),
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
            omagtd_core::view::Row::Task(t, _) => Some(t.title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles(&p.app, "today"), terminal);
    let rows = p.app.view("today".into(), at(0)).unwrap().rows;
    let standup = rows.iter().find(|r| r.title == "Standup").unwrap();
    assert_eq!(standup.timed.as_deref(), Some("09:30"));
    assert!(rows.iter().find(|r| r.title == "Pay rent").unwrap().detail.contains("due"));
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
    a.app.sync_start("correct horse".into(), "Pixel".into(), at(0)).unwrap();
    a.app.add("Buy milk".into(), "inbox".into(), None, at(1)).unwrap();
    a.app.sync_round(at(2)).unwrap();
    assert!(b.app.folder_has_sync());
    assert_eq!(b.app.sync_join("correct horse".into(), "Tablet".into(), at(3)).unwrap(), JoinOutcome::Ready);
    assert_eq!(titles(&b.app, "inbox"), ["Buy milk"]);
    assert_eq!(b.app.sync_setup(), SyncSetup::On { name: "Tablet".into() });
    let devices = b.app.sync_devices(at(4)).unwrap();
    assert!(devices.iter().any(|d| d.name == "Pixel"), "{devices:?}");
}

#[test]
fn actions_during_a_round_are_kept() {
    let folder = Arc::new(Folder(MemStorage::default()));
    let a = phone(&folder);
    a.app.sync_start("pass".into(), "Pixel".into(), at(0)).unwrap();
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
    b.app.sync_join("pass".into(), "Tablet".into(), at(31)).unwrap();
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
    let db = dir.path().join("omagtd.db").to_string_lossy().into_owned();
    let data = dir.path().to_string_lossy().into_owned();
    {
        let app = Omagtd::open(db.clone(), data.clone(), "phone".into(), folder.clone(), Arc::new(Safe::default())).unwrap();
        app.sync_start("pass".into(), "Pixel".into(), at(0)).unwrap();
        app.add("Call mom".into(), "inbox".into(), None, at(1)).unwrap();
    }
    // The key store lost the key (a reset, a damaged file): the list must still open.
    let app = Omagtd::open(db, data, "phone".into(), folder, Arc::new(Safe::default())).expect("opens without its key");
    assert_eq!(titles(&app, "inbox"), ["Call mom"]);
    assert_eq!(app.sync_setup(), SyncSetup::KeyLost);
    assert_eq!(app.sync_round(at(2)).unwrap().problem, None, "no round runs without the key");
}
