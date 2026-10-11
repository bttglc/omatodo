//! Convergence simulation: several devices make random edits with skewed clocks and crashes, while a
//! simulated sync tool copies files between their own copies of the folder late, out of order and
//! partly. Once everything is delivered, every device must hold the same list, and the list must be
//! valid. A failure prints its seed (`OMAGTD_SIM_SEED=<n>` reruns one; `OMAGTD_SIM_SEEDS=<n>` runs
//! more, e.g. 200 before a release; `OMAGTD_SIM_DEBUG=1` prints the stamps of what differs). Ids are
//! random, so a failing seed may need a few runs to fail again.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use super::apply;
use super::crypto::FolderKey;
use super::engine::{Engine, Pause};
use super::folder::{write_atomic, Layout};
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

struct Device {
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
    let result = device.engine.sync_once(&device.store, now(device, step));
    device.engine.fail_after = None;
    if let Ok(report) = result
        && let Some(Pause::MassChange { device: from, .. }) = report.paused
    {
        device.engine.approve_mass_change(&device.store, &from).unwrap();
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
        ("SELECT count(*) FROM task WHERE kind = 2 AND (project_id IS NULL OR project_id NOT IN (SELECT id FROM task))", "headings without a project"),
        ("SELECT count(*) FROM checklist_item WHERE task_id NOT IN (SELECT id FROM task)", "checklist items without a to-do"),
        ("SELECT count(*) FROM task_tag WHERE task_id NOT IN (SELECT id FROM task) OR tag_id NOT IN (SELECT id FROM tag)", "dangling tag links"),
        ("SELECT count(*) FROM task WHERE uid IS NULL", "items without an id"),
    ] {
        let n: i64 = conn.query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "seed {seed}, {who}: {what}");
    }
}

fn new_device(rng: &mut Rng, dir: &Path, secret: &str, i: usize, step_ms: i64) -> Device {
    let root = dir.join(format!("dev{i}")).join("omagtd-sync");
    write_atomic(&root.join("history"), b"H1").unwrap();
    let store = Store::in_memory().unwrap();
    store.set_sync_state("capture", "1").unwrap();
    let id = format!("D{i}");
    let engine = Engine::new(Layout::new(&root), FolderKey::from_secret(secret).unwrap(), &id, "H1", &id);
    let skew_ms = (rng.below(4 * 3600) as i64 - 2 * 3600) * 1000;
    Device { store, engine, root, skew_ms, step_ms, undo: None }
}

/// `step_ms` of simulated time per step (minutes: trimming happens); `late`: one more device joins
/// halfway, starting from a checkpoint.
fn run(seed: u64, devices_n: usize, steps: i64, step_ms: i64, late: bool) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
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
            let report = device.engine.sync_once(&device.store, now(device, steps + round)).unwrap();
            if let Some(Pause::MassChange { device: from, .. }) = report.paused {
                device.engine.approve_mass_change(&device.store, &from).unwrap();
            }
        }
        deliver(&mut rng, &devices, 100);
    }
    let first = values(&devices[0].store);
    for device in &devices {
        check_invariants(&device.store, seed, &device.engine.device);
        let mine = values(&device.store);
        if mine != first && std::env::var("OMAGTD_SIM_DEBUG").is_ok() {
            for key in first.keys().chain(mine.keys()).filter(|k| first.get(*k) != mine.get(*k)).take(2) {
                for d in &devices {
                    let conn = d.store.conn();
                    let stamps: Vec<(String, String)> = conn
                        .prepare("SELECT field, stamp FROM field_stamp WHERE uid = ?1 AND field IN ('start', 'project', 'start_date', 'area', 'heading')")
                        .unwrap()
                        .query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))
                        .unwrap()
                        .map(Result::unwrap)
                        .collect();
                    let v = values(&d.store).get(key).map(|f| (f.get("start").cloned(), f.get("project").cloned(), f.get("start_date").cloned()));
                    eprintln!("DBG {key} {}: {v:?} {stamps:?}", d.engine.device);
                }
                let project = first.get(key).and_then(|f| f.get("project")).and_then(|p| p.as_str().map(str::to_string));
                for d in &devices {
                    let tombs: Vec<(String, String)> = d.store.conn().prepare("SELECT uid, stamp FROM tombstone").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).filter(|(u, _)| Some(u) == project.as_ref()).collect();
                    eprintln!("DBG tomb {}: {tombs:?}", d.engine.device);
                }
            }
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
    if let Some(seed) = std::env::var("OMAGTD_SIM_SEED").ok().and_then(|s| s.parse().ok()) {
        return vec![seed];
    }
    let n = std::env::var("OMAGTD_SIM_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(default);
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
