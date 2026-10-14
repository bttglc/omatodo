//! Convergence simulation: several devices make random edits with skewed clocks and crashes, while a
//! simulated sync tool copies files between their own copies of the folder late, out of order and
//! partly. Once everything is delivered, every device must hold the same list, and the list must be
//! valid. A failure prints its seed (`OMATODO_SIM_SEED=<n>` reruns one; `OMATODO_SIM_SEEDS=<n>` runs
//! more, e.g. 200 before a release; `OMATODO_SIM_DEBUG=1` explains the first item that differs: its
//! changes in every file, its stamps on every device, and the checkpoints). Ids are
//! random, so a failing seed may need a few runs to fail again.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::apply;
use super::crypto::FolderKey;
use super::engine::{Engine, Pause};
use super::folder::{write_atomic, Layout};
use super::storage::{Entry, FsStorage, Storage};
use crate::domain::day::Day;
use crate::domain::task::Status;
use crate::domain::when::{placement, When};
use crate::store::{Destination, NewTask, Snapshot, Store};

/// xorshift64*: reproducible from a seed, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// A phone's folder: replacing a file removes it at once and writes the new one only at the
/// device's next sync, the window a phone's document API leaves (the sync tool may copy in between).
#[derive(Default)]
struct PhoneStorage {
    pending: Mutex<Vec<(PathBuf, Vec<u8>)>>,
}

impl PhoneStorage {
    fn settle(&self) {
        for (path, bytes) in self.pending.lock().unwrap().drain(..) {
            FsStorage.write(&path, &bytes).unwrap();
        }
    }
}

impl Storage for PhoneStorage {
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        FsStorage.list(dir)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        if self.pending.lock().unwrap().iter().any(|(p, _)| p == path) {
            return Err(io::ErrorKind::NotFound.into());
        }
        FsStorage.read(path)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut pending = self.pending.lock().unwrap();
        if path.exists() || pending.iter().any(|(p, _)| p == path) {
            FsStorage.remove(path)?;
            pending.retain(|(p, _)| p != path);
            pending.push((path.to_path_buf(), bytes.to_vec()));
            return Ok(());
        }
        FsStorage.write(path, bytes)
    }

    fn make_dir(&self, dir: &Path) -> io::Result<()> {
        FsStorage.make_dir(dir)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.pending.lock().unwrap().retain(|(p, _)| p != path);
        FsStorage.remove(path)
    }

    fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        self.pending.lock().unwrap().retain(|(p, _)| !p.starts_with(dir));
        FsStorage.remove_dir(dir)
    }

    fn is_dir(&self, path: &Path) -> bool {
        FsStorage.is_dir(path)
    }
}

struct Device {
    /// The first device is a phone (see `PhoneStorage`).
    phone: Option<Arc<PhoneStorage>>,
    store: Store,
    engine: Engine,
    root: std::path::PathBuf,
    skew_ms: i64,
    step_ms: i64,
    undo: Option<Snapshot>,
}

const BASE_MS: i64 = 1_791_676_800_000;

fn day(n: i64) -> Day {
    crate::domain::day::from_text("2026-10-11").unwrap() + chrono::Duration::days(n)
}

/// Copies the files under `from` that `to` lacks or has differently, each with `percent` chance;
/// files gone from `from` are deleted from `to` the same way. One device's own folder at a time.
fn replicate(rng: &mut Rng, from: &Path, to: &Path, percent: u64) {
    let Ok(entries) = fs::read_dir(from) else { return };
    let mut present = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().into_string().unwrap_or_default();
        if name.starts_with(".tmp") {
            continue;
        }
        present.push(name.clone());
        let (src, dst) = (entry.path(), to.join(&name));
        if src.is_dir() {
            replicate(rng, &src, &dst, percent);
        } else if fs::read(&src).ok() != fs::read(&dst).ok() && rng.chance(percent) {
            write_atomic(&dst, &fs::read(&src).unwrap()).unwrap();
        }
    }
    if let Ok(entries) = fs::read_dir(to) {
        for entry in entries.flatten() {
            let name = entry.file_name().into_string().unwrap_or_default();
            if !present.contains(&name) && entry.path().is_file() && rng.chance(percent) {
                fs::remove_file(entry.path()).unwrap();
            }
        }
    }
}

/// Every device's own folder copied into every other device's copy.
fn deliver(rng: &mut Rng, devices: &[Device], percent: u64) {
    for (i, owner) in devices.iter().enumerate() {
        let own = owner.root.join("devices").join(&owner.engine.device);
        for (j, other) in devices.iter().enumerate() {
            if i != j {
                replicate(rng, &own, &other.root.join("devices").join(&owner.engine.device), percent);
            }
        }
    }
}

fn now(device: &Device, step: i64) -> i64 {
    BASE_MS + step * device.step_ms + device.skew_ms
}

fn ids(store: &Store) -> Vec<i64> {
    store.all_tasks().unwrap().into_iter().filter(|t| t.repeat_template.is_none() && t.repeat_rule.is_none()).map(|t| t.id).collect()
}

/// One random edit, as a person would make it in the window.
fn edit(rng: &mut Rng, device: &mut Device, step: i64) {
    let s = &device.store;
    let t = now(device, step) / 1000;
    let tasks = ids(s);
    let pick = |rng: &mut Rng| tasks.get(rng.below(tasks.len())).copied();
    match rng.below(14) {
        0 | 1 => {
            s.insert(NewTask { title: format!("T{step}-{}", device.engine.device), now: t, ..NewTask::default() }).unwrap();
        }
        2 => {
            if let Some(id) = pick(rng) {
                s.update_title(id, &format!("R{step}"), t).unwrap();
            }
        }
        3 => {
            if let Some(id) = pick(rng) {
                let notes = s.all_tasks().unwrap().into_iter().find(|x| x.id == id).map(|x| x.notes).unwrap_or_default();
                let line = format!("line {step} {}", device.engine.device);
                let notes = if rng.chance(50) { format!("{line}\n{notes}") } else { format!("{notes}\n{line}") };
                s.update_notes(id, notes.trim_matches('\n'), t).unwrap();
            }
        }
        4 => {
            if let Some(id) = pick(rng) {
                s.set_trashed(id, rng.chance(70), t).unwrap();
            }
        }
        5 => {
            if let Some(id) = pick(rng) {
                let status = if rng.chance(70) { Status::Completed } else { Status::Open };
                s.set_status(id, status, t).unwrap();
            }
        }
        6 => {
            s.empty_trash().unwrap();
        }
        7 => {
            let project = s
                .insert(NewTask { title: format!("P{step}"), kind: crate::domain::task::Kind::Project, now: t, ..NewTask::default() })
                .unwrap();
            if let Some(id) = pick(rng) {
                s.move_task(id, Destination::Project(project), t).unwrap();
            }
        }
        8 => {
            if let Some(id) = pick(rng) {
                let tags: Vec<String> = ["errands", "calls", "Home"].iter().filter(|_| rng.chance(50)).map(|t| t.to_string()).collect();
                s.set_task_tags(id, &tags).unwrap();
            }
        }
        9 => {
            if let Some(id) = pick(rng) {
                s.add_checklist_item(id, &format!("item {step}")).unwrap();
            }
        }
        10 => {
            if let Some(id) = pick(rng) {
                let when = [When::Today, When::Someday, When::Anytime, When::Inbox, When::Date(day(rng.below(3) as i64))][rng.below(5)];
                s.apply_placement(id, &placement(when, day(0)), t).unwrap();
            }
        }
        11 => {
            if let Some(id) = pick(rng) {
                s.move_task(id, Destination::Inbox, t).unwrap();
            }
        }
        12 => device.undo = Some(s.snapshot().unwrap()),
        _ => {
            if let Some(snapshot) = device.undo.take() {
                s.restore(&snapshot).unwrap();
            }
        }
    }
    // Days pass: scheduled to-dos move into Today on every device by itself.
    if rng.chance(10) {
        s.promote_due(day(rng.below(3) as i64), t).unwrap();
    }
}

fn sync(rng: &mut Rng, device: &mut Device, step: i64) {
    if rng.chance(8) {
        device.engine.fail_after = Some(1 + rng.below(2) as u8);
    }
    if let Some(phone) = &device.phone {
        phone.settle();
    }
    let result = device.engine.sync_once(&device.store, now(device, step));
    device.engine.fail_after = None;
    log_written(device);
    if let Ok(report) = result
        && let Some(Pause::MassChange { device: from, .. }) = report.paused
    {
        device.engine.approve_mass_change(&device.store, &from).unwrap();
    }
}

thread_local! {
    /// With OMATODO_SIM_DEBUG: every change file each device wrote, kept before trimming deletes it.
    static WRITTEN: std::cell::RefCell<BTreeMap<(String, u64), Vec<super::format::Change>>> = Default::default();
}

fn log_written(device: &Device) {
    if std::env::var("OMATODO_SIM_DEBUG").is_err() {
        return;
    }
    let me = &device.engine.device;
    for n in device.engine.layout.change_numbers(me).unwrap_or_default() {
        if WRITTEN.with(|w| w.borrow().contains_key(&(me.clone(), n))) {
            continue;
        }
        let Ok(bytes) = fs::read(device.engine.layout.change_file(me, n)) else { continue };
        let Ok(plain) = device.engine.key.decrypt(&bytes) else { continue };
        let Ok(file) = super::format::ChangeFile::from_bytes(&plain) else { continue };
        WRITTEN.with(|w| w.borrow_mut().insert((me.clone(), n), file.changes));
    }
}

/// With OMATODO_SIM_DEBUG: everything known about one item that differs, and what it refers to.
fn explain(devices: &[Device], uid: &str) {
    let mut referred: Vec<String> = Vec::new();
    WRITTEN.with(|w| {
        for ((owner, n), changes) in w.borrow().iter() {
            for c in changes.iter().filter(|c| c.uid == uid) {
                eprintln!("EXPLAIN file {owner}:{n} {} {:?} {}", c.stamp, c.op, serde_json::to_string(&c.fields).unwrap());
                for field in ["project", "area", "heading"] {
                    if let Some(Value::String(other)) = c.fields.get(field)
                        && !referred.contains(other)
                    {
                        referred.push(other.clone());
                    }
                }
            }
        }
        for other in &referred {
            for ((owner, n), changes) in w.borrow().iter() {
                for c in changes.iter().filter(|c| &c.uid == other) {
                    let fields: BTreeMap<_, _> = c.fields.iter().filter(|(f, _)| ["title", "trashed", "kind", "status"].contains(&f.as_str())).collect();
                    eprintln!("EXPLAIN   referred {other} in {owner}:{n} {} {:?} {fields:?}", c.stamp, c.op);
                }
            }
        }
    });
    for d in devices {
        let conn = d.store.conn();
        let x: Option<(Option<i64>, Option<String>)> = conn
            .query_row("SELECT t.project_id, p.uid FROM task t LEFT JOIN task p ON p.id = t.project_id WHERE t.uid = ?1", [uid], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        eprintln!("EXPLAIN {} item's project here: {x:?}", d.engine.device);
        for other in &referred {
            let tomb: Option<String> = conn.query_row("SELECT stamp FROM tombstone WHERE uid = ?1", [other], |r| r.get(0)).ok();
            let row: Option<(i64, i64)> = conn.query_row("SELECT id, trashed FROM task WHERE uid = ?1", [other], |r| Ok((r.get(0)?, r.get(1)?))).ok();
            eprintln!("EXPLAIN {}   referred {other}: row {row:?} tombstone {tomb:?}", d.engine.device);
        }
    }
    for d in devices {
        let conn = d.store.conn();
        let rows = |sql: &str, arg: &str| -> Vec<String> {
            conn.prepare(sql).unwrap().query_map([arg], |r| Ok(format!("{}={}", r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap().map(Result::unwrap).collect()
        };
        eprintln!("EXPLAIN {} stamps {:?}", d.engine.device, rows("SELECT field, stamp FROM field_stamp WHERE uid = ?1 ORDER BY field", uid));
        eprintln!("EXPLAIN {} seen {:?}", d.engine.device, rows("SELECT key, value FROM sync_state WHERE key LIKE ?1 OR key IN ('written', 'next_file')", "seen:%"));
        eprintln!("EXPLAIN {} pending {:?}", d.engine.device, rows("SELECT uid, line FROM pending WHERE line LIKE ?1", &format!("%{uid}%")));
        for other in d.engine.layout.device_ids().unwrap_or_default() {
            let Ok(bytes) = fs::read(d.engine.layout.checkpoint(&other)) else { continue };
            let Ok(cp) = super::format::Checkpoint::from_bytes(&d.engine.key.decrypt(&bytes).unwrap()) else { continue };
            let item = cp.items.get(uid).map(|i| i.fields.iter().filter(|(f, _)| ["start", "area", "heading", "project"].contains(&f.as_str())).map(|(f, (v, s))| format!("{f}={v}@{s}")).collect::<Vec<_>>());
            eprintln!("EXPLAIN {}'s copy: checkpoint of {other} covers {:?}; item {item:?}", d.engine.device, cp.covers);
        }
    }
}

type Values = BTreeMap<String, BTreeMap<String, Value>>;

/// The list as a person sees it (a tag link that is off is no link).
fn values(store: &Store) -> Values {
    apply::items(store)
        .unwrap()
        .into_iter()
        .filter(|(_, item)| item.fields.get(super::format::PRESENT).is_none_or(|(v, _)| *v == Value::Bool(true)))
        .map(|(uid, item)| (uid, item.fields.into_iter().map(|(f, (v, _))| (f, v)).collect()))
        .collect()
}

/// The list makes sense on its own: references point at things that exist.
fn check_invariants(store: &Store, seed: u64, who: &str) {
    let conn = store.conn();
    for (sql, what) in [
        ("SELECT count(*) FROM task WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM task)", "to-dos in missing projects"),
        ("SELECT count(*) FROM task WHERE heading_id IS NOT NULL AND heading_id NOT IN (SELECT id FROM task)", "to-dos under missing headings"),
        ("SELECT count(*) FROM task WHERE area_id IS NOT NULL AND area_id NOT IN (SELECT id FROM area)", "items in missing areas"),
        ("SELECT count(*) FROM checklist_item WHERE task_id NOT IN (SELECT id FROM task)", "checklist items without a to-do"),
        ("SELECT count(*) FROM task_tag WHERE task_id NOT IN (SELECT id FROM task) OR tag_id NOT IN (SELECT id FROM tag)", "dangling tag links"),
        ("SELECT count(*) FROM task WHERE uid IS NULL", "items without an id"),
    ] {
        let n: i64 = conn.query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "seed {seed}, {who}: {what}");
    }
}

fn new_device(rng: &mut Rng, dir: &Path, secret: &str, i: usize, step_ms: i64) -> Device {
    let root = dir.join(format!("dev{i}")).join("omatodo-sync");
    write_atomic(&root.join("history"), b"H1").unwrap();
    let store = Store::in_memory().unwrap();
    store.set_sync_state("capture", "1").unwrap();
    let id = format!("D{i}");
    let phone = (i == 0).then(|| Arc::new(PhoneStorage::default()));
    let layout = match &phone {
        Some(phone) => Layout::with_storage(&root, phone.clone() as Arc<dyn Storage>),
        None => Layout::new(&root),
    };
    let engine = Engine::new(layout, FolderKey::from_secret(secret).unwrap(), &id, "H1", &id);
    let skew_ms = (rng.below(4 * 3600) as i64 - 2 * 3600) * 1000;
    Device { phone, store, engine, root, skew_ms, step_ms, undo: None }
}

/// `step_ms` of simulated time per step (minutes: trimming happens); `late`: one more device joins
/// halfway, starting from a checkpoint.
fn run(seed: u64, devices_n: usize, steps: i64, step_ms: i64, late: bool) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    WRITTEN.with(|w| w.borrow_mut().clear());
    let dir = tempfile::tempdir().unwrap();
    let secret = FolderKey::generate().to_secret();
    let mut devices: Vec<Device> = (0..devices_n).map(|i| new_device(&mut rng, dir.path(), &secret, i, step_ms)).collect();
    for step in 0..steps {
        if late && step == steps / 2 {
            // A new device: everything the others have is delivered to it, then it starts from a checkpoint.
            let joining = new_device(&mut rng, dir.path(), &secret, devices.len(), step_ms);
            devices.push(joining);
            deliver(&mut rng, &devices, 100);
            let last = devices.len() - 1;
            let device = &mut devices[last];
            device.engine.start_from_checkpoint(&device.store).unwrap();
        }
        let who = rng.below(devices.len());
        if rng.chance(70) {
            edit(&mut rng, &mut devices[who], step);
        }
        if rng.chance(40) {
            sync(&mut rng, &mut devices[who], step);
        }
        if rng.chance(30) {
            deliver(&mut rng, &devices, 50);
        }
    }
    // Everything delivered: rounds of sync and delivery until nothing changes.
    for round in 0..12 {
        for device in devices.iter_mut() {
            device.engine.fail_after = None;
            if let Some(phone) = &device.phone {
                phone.settle();
            }
            let report = device.engine.sync_once(&device.store, now(device, steps + round)).unwrap();
            log_written(device);
            if let Some(Pause::MassChange { device: from, .. }) = report.paused {
                device.engine.approve_mass_change(&device.store, &from).unwrap();
            }
        }
        deliver(&mut rng, &devices, 100);
    }
    if late && std::env::var("OMATODO_SIM_DEBUG").is_ok() {
        eprintln!("EXPLAIN late device: {}", devices[devices.len() - 1].engine.device);
    }
    let first = values(&devices[0].store);
    for device in &devices {
        check_invariants(&device.store, seed, &device.engine.device);
        let mine = values(&device.store);
        if mine != first
            && std::env::var("OMATODO_SIM_DEBUG").is_ok()
            && let Some(key) = first.keys().chain(mine.keys()).find(|k| first.get(*k) != mine.get(*k))
        {
            explain(&devices, key);
        }
        if mine != first {
            let differing: Vec<_> = first
                .keys()
                .chain(mine.keys())
                .filter(|k| first.get(*k) != mine.get(*k))
                .take(12)
                .map(|k| (k.clone(), first.get(k).cloned(), mine.get(k).cloned()))
                .collect();
            panic!("seed {seed}: {} differs from D0 ({} vs {} items): {differing:#?}", device.engine.device, mine.len(), first.len());
        }
    }
}

fn seeds(default: u64) -> Vec<u64> {
    if let Some(seed) = std::env::var("OMATODO_SIM_SEED").ok().and_then(|s| s.parse().ok()) {
        return vec![seed];
    }
    let n = std::env::var("OMATODO_SIM_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(default);
    (1..=n).collect()
}

#[test]
fn random_histories_converge() {
    for seed in seeds(16) {
        run(seed, 3 + (seed % 3) as usize, 80, 1_000, false);
    }
}

#[test]
fn converges_with_trimming_and_a_late_device() {
    for seed in seeds(8) {
        run(seed, 3, 120, 120_000, true);
    }
}
