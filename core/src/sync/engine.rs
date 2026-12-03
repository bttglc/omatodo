//! One round of sync, the same for the window, quick entry, `omatodo add`, the timer and `omatodo
//! sync`: (1) this device's new changes are stamped and stored in the database as the next numbered
//! batch, (2) written to the folder, (3) marked written — a crash repeats from the last finished
//! step, rewriting the same file; then every other device's files are applied in number order,
//! waiting at a gap; then this device's device file says how far it has read; and at most hourly it
//! trims its own change files that every listed device has read, after writing a checkpoint.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use super::apply;
use super::clock::{derived_from, is_far_ahead, Hlc, Stamp};
use super::crypto::FolderKey;
use super::folder::{valid_id, Layout};
use super::format::{Change, ChangeFile, Checkpoint, DeviceFile, FormatError, Kind, Op, ThemeFile, PRESENT, VERSION};
use crate::store::{OutboxRow, Store};

/// How often own change files are trimmed, and the device file is refreshed when nothing changed.
const HOURLY_MS: i64 = 3_600_000;
/// How long a gap in another device's files is waited on before asking: a sync tool can deliver a
/// deletion before a creation, and a phone replaces a file by removing it first.
pub const GAP_PATIENCE_MS: i64 = 600_000;

/// Removals in one sync that pause it until the person agrees: more than this many…
pub const BRAKE_ITEMS: usize = 50;
/// …or more than a quarter of the list, from this many on (small lists never pause).
pub const BRAKE_MIN_SHARE: usize = 10;

pub struct Engine {
    pub layout: Layout,
    pub key: FolderKey,
    pub device: String,
    pub history: String,
    pub name: String,
    /// Test hook: stop a run right after write step 1 or 2, as a crash would.
    #[doc(hidden)]
    pub fail_after: Option<u8>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Changes sent (written to the folder) in this run.
    pub sent: usize,
    /// Changes applied from other devices.
    pub applied: usize,
    pub paused: Option<Pause>,
    /// Files that didn't decrypt or parse (still syncing, or damaged): `(device, number)`.
    pub unreadable: Vec<(String, u64)>,
    /// Devices whose clock is far ahead of this one's.
    pub clock_ahead: Vec<String>,
    /// Own change files deleted by trimming.
    pub trimmed: usize,
    /// Other devices' changes left out because they couldn't be applied (see `apply::Applied`).
    pub skipped: usize,
}

/// Another device, as this one sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// When it last wrote its device file (its own clock).
    pub active_ms: Option<i64>,
    /// Change files in the folder it hasn't read yet (what it holds back from trimming).
    pub waiting: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pause {
    /// Another device's changes would remove a lot at once; waits for the person.
    MassChange { device: String, removed: usize },
    /// The folder isn't there (unmounted, renamed): changes wait in the database.
    FolderMissing,
    /// A device writes a newer format: update omatodo here.
    NewerFormat { device: String },
    /// This device can't just catch up: ask (get up to date / merge).
    Returning(ReturnReason),
    /// This database was copied from another device.
    CopiedDatabase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReturnReason {
    Removed { by: String, at_ms: i64 },
    NewHistory,
    /// Another device changed the folder's key: the new passphrase lets this one back in.
    NewKey,
    Gap { device: String },
}

impl Engine {
    pub fn new(layout: Layout, key: FolderKey, device: &str, history: &str, name: &str) -> Engine {
        Engine { layout, key, device: device.into(), history: history.into(), name: name.into(), fail_after: None }
    }

    pub fn sync_once(&mut self, store: &Store, now_ms: i64) -> Result<Report> {
        let mut report = Report::default();
        // 1. This device's changes are stamped before anything else is applied: an edit made just
        // before another device's change arrives keeps its place in time.
        let mut hlc = self.stamp_outbox(store, now_ms)?;
        if self.fail_after == Some(1) {
            bail!("stopped after step 1 (test)");
        }
        if !self.layout.is_dir(&self.layout.root) {
            report.paused = Some(Pause::FolderMissing);
            return Ok(report);
        }
        // Cache removals for this round so we don't walk and decrypt removal marks 4 times.
        let removals = self.removals()?;
        // Nothing is written while this device can't simply catch up (its changes wait here).
        if let Some(reason) = self.returning_with(&removals)? {
            report.paused = Some(Pause::Returning(reason));
            return Ok(report);
        }
        let removed: HashSet<String> = removals.into_iter().map(|(_, id, _)| id).collect();
        // 2 and 3.
        report.sent = self.write_batches(store)?;
        self.read_others_with(store, &mut hlc, now_ms, &mut report, &removed)?;
        store.set_sync_state("clock", &hlc.last.to_string())?;
        self.forget_removed_with(&removed)?;
        self.write_device_file(store, now_ms)?;
        // Leftovers of writes cut off long ago (best effort: never fails a round).
        let _ = self.layout.clear_cut_off_writes(&self.device);
        // Hourly, starting an hour after sync began on this device (also resets on backward clock jump).
        match store.sync_state("last_trim")?.and_then(|s| s.parse::<i64>().ok()) {
            None => store.set_sync_state("last_trim", &now_ms.to_string())?,
            Some(last) if now_ms < last => store.set_sync_state("last_trim", &now_ms.to_string())?,
            Some(last) if now_ms.saturating_sub(last) >= HOURLY_MS => report.trimmed = self.trim_with(store, now_ms, &removed)?,
            Some(_) => {}
        }
        Ok(report)
    }

    /// Puts the colors this computer shows in its folder, for other devices (the phone) to use;
    /// writes only when they changed. Returns whether it wrote.
    pub fn publish_theme(&self, store: &Store, theme: &ThemeFile) -> Result<bool> {
        if !self.layout.is_dir(&self.layout.root) {
            return Ok(false);
        }
        let bytes = theme.to_bytes();
        let hash = super::ids::hashed(&String::from_utf8_lossy(&bytes));
        let path = self.layout.theme_file(&self.device);
        if store.sync_state("theme_hash")?.as_deref() == Some(hash.as_str()) && self.layout.exists(&path) {
            return Ok(false);
        }
        self.layout.write(&path, &self.key.encrypt(&bytes)?)?;
        store.set_sync_state("theme_hash", &hash)?;
        Ok(true)
    }

    /// Every other device's colors, with when that device was last active (0: unknown).
    pub fn themes(&self) -> Vec<(String, i64, ThemeFile)> {
        let removed = self.removed_devices().unwrap_or_default();
        self.layout
            .device_ids()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| *d != self.device && !removed.contains(d))
            .filter_map(|d| {
                let bytes = self.layout.read(&self.layout.theme_file(&d)).ok()?;
                let theme = ThemeFile::from_bytes(&self.key.decrypt(&bytes).ok()?).ok()?;
                let active_ms = self.device_file(&d).map_or(0, |f| f.active_ms);
                Some((d, active_ms, theme))
            })
            .collect()
    }

    /// Writes a checkpoint and deletes own change files every listed device has read.
    pub fn trim(&mut self, store: &Store, now_ms: i64) -> Result<usize> {
        let removed = self.removed_devices()?;
        self.trim_with(store, now_ms, &removed)
    }

    fn trim_with(&mut self, store: &Store, now_ms: i64, removed: &HashSet<String>) -> Result<usize> {
        store.set_sync_state("last_trim", &now_ms.to_string())?;
        let mine = self.layout.change_numbers(&self.device)?;
        if mine.is_empty() {
            return Ok(0);
        }
        let mut read_by_all = written(store)?;
        for other in self.layout.device_ids()?.into_iter().filter(|d| *d != self.device && !removed.contains(d)) {
            let seen = self.device_file(&other).and_then(|f| f.seen.get(&self.device).copied()).unwrap_or(0);
            read_by_all = read_by_all.min(seen);
        }
        let doomed: Vec<u64> = mine.into_iter().filter(|n| *n <= read_by_all).collect();
        if doomed.is_empty() {
            return Ok(0);
        }
        self.write_checkpoint(store)?;
        for n in &doomed {
            self.layout.remove(&self.layout.change_file(&self.device, *n))?;
        }
        Ok(doomed.len())
    }

    /// For a new device: starts from the checkpoints in the folder. All of them are applied —
    /// applying a checkpoint is like applying every change in it, in any order — so each device's
    /// trimmed changes are covered by at least its own. Returns whether there were any.
    pub fn start_from_checkpoint(&mut self, store: &Store) -> Result<bool> {
        let checkpoints = self.checkpoints()?;
        let mut hlc = clock(store, &self.device)?;
        for checkpoint in &checkpoints {
            self.take_checkpoint(store, checkpoint, &mut hlc)?;
        }
        store.set_sync_state("clock", &hlc.last.to_string())?;
        Ok(!checkpoints.is_empty())
    }

    /// The readable checkpoints of this history in the folder.
    fn checkpoints(&self) -> Result<Vec<Checkpoint>> {
        let mut found = Vec::new();
        for other in self.layout.device_ids()?.into_iter().filter(|d| *d != self.device) {
            let Ok(bytes) = self.layout.read(&self.layout.checkpoint(&other)) else { continue };
            let Ok(plain) = self.key.decrypt(&bytes) else { continue };
            let Ok(checkpoint) = Checkpoint::from_bytes(&plain) else { continue };
            if checkpoint.history == self.history && checkpoint.device == other {
                found.push(checkpoint);
            }
        }
        Ok(found)
    }

    /// Applies a checkpoint and moves "seen" up to what it covers.
    /// Returns how many items it changed or removed here.
    fn take_checkpoint(&self, store: &Store, checkpoint: &Checkpoint, hlc: &mut Hlc) -> Result<usize> {
        let applied = apply::apply_checkpoint(store, checkpoint, hlc)?;
        store.in_write_tx(|| {
            for (device, n) in &checkpoint.covers {
                if *device != self.device && valid_id(device) {
                    store.conn().execute(
                        "INSERT INTO sync_state (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = CAST(MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER)) AS TEXT)",
                        params![format!("seen:{device}"), n.to_string()],
                    )?;
                }
            }
            store.set_sync_state("clock", &hlc.last.to_string())?;
            Ok(())
        })?;
        Ok(applied.changed + applied.removed)
    }

    /// Queues changes this device already stamped (its whole list, when it starts or merges) as the
    /// next batch; the next run writes it.
    pub fn enqueue(&self, store: &Store, changes: Vec<Change>) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        store.in_write_tx(|| {
            let number: u64 = store.sync_state("next_file")?.and_then(|s| s.parse().ok()).unwrap_or(1);
            let next = number.checked_add(1).ok_or_else(|| anyhow::anyhow!("change file number overflow"))?;
            let file = ChangeFile { version: VERSION, history: self.history.clone(), device: self.device.clone(), number, changes };
            store.conn().execute("INSERT INTO batch (number, body) VALUES (?1, ?2)", params![number as i64, file.to_bytes()])?;
            store.conn().execute(
                "INSERT INTO sync_state (key, value) VALUES ('next_file', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [next.to_string()],
            )?;
            Ok(())
        })
    }

    /// Applies everything in the folder to `store` and writes nothing (to see what joining brings).
    pub fn preview(&self, store: &Store) -> Result<()> {
        let mut hlc = Hlc::new(&self.device, None);
        for checkpoint in self.checkpoints()? {
            self.take_checkpoint(store, &checkpoint, &mut hlc)?;
        }
        let removed = self.removed_devices()?;
        self.read_others_with(store, &mut hlc, 0, &mut Report::default(), &removed)
    }

    /// The other devices in the folder (removed ones left out), for the device list.
    pub fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let removed = self.removed_devices()?;
        let ids: Vec<String> = self.layout.device_ids()?.into_iter().filter(|d| !removed.contains(d)).collect();
        // Read each device's change numbers once instead of O(D^2) directory walks.
        let mut numbers_by_owner: HashMap<&str, Vec<u64>> = HashMap::with_capacity(ids.len());
        for owner in &ids {
            numbers_by_owner.insert(owner.as_str(), self.layout.change_numbers(owner)?);
        }
        let mut out = Vec::new();
        for id in ids.iter().filter(|d| **d != self.device) {
            let file = self.device_file(id);
            let seen = file.as_ref().map(|f| f.seen.clone()).unwrap_or_default();
            let mut waiting = 0;
            for owner in ids.iter().filter(|o| *o != id) {
                let read = seen.get(owner).copied().unwrap_or(0);
                if let Some(nums) = numbers_by_owner.get(owner.as_str()) {
                    // `nums` is sorted ascending: count elements > read via partition_point.
                    let idx = nums.partition_point(|&n| n <= read);
                    waiting += nums.len() - idx;
                }
            }
            out.push(DeviceInfo {
                id: id.clone(),
                name: file.as_ref().map_or_else(|| id.clone(), |f| f.name.clone()),
                active_ms: file.map(|f| f.active_ms),
                waiting,
            });
        }
        Ok(out)
    }

    /// The person agreed to a mass change from `device`: the next sync applies it.
    pub fn approve_mass_change(&self, store: &Store, device: &str) -> Result<()> {
        let last = self.layout.change_numbers(device)?.last().copied().unwrap_or(0);
        store.set_sync_state(&format!("brake_ok:{device}"), &last.to_string())
    }

    /// Step 1: the outbox becomes the next numbered batch, stamped, in the database.
    /// Loads and saves the HLC inside the write transaction so concurrent processes never share stamps.
    fn stamp_outbox(&self, store: &Store, now_ms: i64) -> Result<Hlc> {
        if !store.has_outbox()? {
            return clock(store, &self.device);
        }
        // Read under the write lock: another process can't stamp the same rows at the same time.
        store.in_write_tx(|| {
            let mut hlc = clock(store, &self.device)?;
            let rows = store.outbox()?;
            let Some(last) = rows.last().map(|r| r.seq) else { return Ok(hlc) };
            let changes = compose(store.conn(), &rows, &mut hlc, now_ms)?;
            if !changes.is_empty() {
                let number: u64 = store.sync_state("next_file")?.and_then(|s| s.parse().ok()).unwrap_or(1);
                let next = number.checked_add(1).ok_or_else(|| anyhow::anyhow!("change file number overflow"))?;
                for change in &changes {
                    remember_own(store.conn(), change)?;
                }
                let file = ChangeFile { version: VERSION, history: self.history.clone(), device: self.device.clone(), number, changes };
                store.conn().execute("INSERT INTO batch (number, body) VALUES (?1, ?2)", params![number as i64, file.to_bytes()])?;
                store.conn().execute(
                    "INSERT INTO sync_state (key, value) VALUES ('next_file', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [next.to_string()],
                )?;
            }
            store.conn().execute("DELETE FROM outbox WHERE seq <= ?1", [last])?;
            store.set_sync_state("clock", &hlc.last.to_string())?;
            Ok(hlc)
        })
    }

    /// Steps 2 and 3: each stored batch is written to the folder, then forgotten.
    fn write_batches(&self, store: &Store) -> Result<usize> {
        let conn = store.conn();
        let batches: Vec<(i64, Vec<u8>)> = conn
            .prepare("SELECT number, body FROM batch ORDER BY number")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut sent = 0;
        for (number, body) in batches {
            self.layout.write(&self.layout.change_file(&self.device, number as u64), &self.key.encrypt(&body)?)?;
            if self.fail_after == Some(2) {
                bail!("stopped after step 2 (test)");
            }
            store.in_write_tx(|| {
                store.conn().execute("DELETE FROM batch WHERE number = ?1", [number])?;
                store.conn().execute(
                    "INSERT INTO sync_state (key, value) VALUES ('written', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = CAST(MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER)) AS TEXT)",
                    [number.to_string()],
                )?;
                Ok(())
            })?;
            sent += ChangeFile::from_bytes(&body).map(|f| f.changes.len()).unwrap_or(0);
        }
        Ok(sent)
    }

    /// Why this device can't simply catch up, if it can't.
    fn returning_with(&self, removals: &[(String, String, i64)]) -> Result<Option<ReturnReason>> {
        for (by, removed, at_ms) in removals {
            if *removed == self.device {
                return Ok(Some(ReturnReason::Removed { by: by.clone(), at_ms: *at_ms }));
            }
        }
        let sealed_read = self.layout.read(&self.layout.sealed_history());
        let sealed = sealed_read
            .as_ref()
            .ok()
            .and_then(|bytes| self.key.decrypt(bytes).ok())
            .and_then(|plain| String::from_utf8(plain).ok())
            .map(|s| s.trim().to_string());
        if sealed_read.is_ok() && sealed.is_none() && !self.reads_a_peer() {
            // The sealed history doesn't open with this key, and nothing else here does: the key
            // was changed (a damaged or half-synced file leaves other devices' files readable).
            return Ok(Some(ReturnReason::NewKey));
        }
        match sealed {
            Some(history) if history != self.history => return Ok(Some(ReturnReason::NewHistory)),
            Some(_) => {}
            // A folder from before the history was sealed (or its sealed copy went missing): seal
            // this one when the plain note agrees. A plain note that differs is never taken on trust.
            None => {
                let plain = self.layout.read_text(&self.layout.history()).unwrap_or_default();
                if plain.trim().is_empty() || plain.trim() == self.history {
                    let _ = seal_history(&self.layout, &self.key, &self.history);
                }
            }
        }
        Ok(None)
    }

    /// Whether another device's file here still opens with this device's key.
    fn reads_a_peer(&self) -> bool {
        self.layout.device_ids().unwrap_or_default().iter().filter(|d| **d != self.device).any(|d| self.device_file(d).is_some())
    }

    /// Marks `device` as removed from the folder (everywhere): encrypted, so only a device with
    /// the folder's key can remove another.
    pub fn mark_removed(&self, device: &str, now_ms: i64) -> Result<()> {
        anyhow::ensure!(valid_id(device), "invalid device id {device:?}");
        let mark = RemovalMark {
            version: VERSION,
            history: self.history.clone(),
            remover: Some(self.device.clone()),
            removed: device.to_string(),
            at_ms: now_ms,
        };
        let path = self.layout.removed_dir(&self.device).join(format!("{device}.age"));
        self.layout.write(&path, &self.key.encrypt(&serde_json::to_vec(&mark)?)?)?;
        Ok(())
    }

    /// `(remover, removed, when)` for every removal mark that opens with the folder's key and is
    /// about this history; anything else in a `removed` folder is ignored.
    fn removals(&self) -> Result<Vec<(String, String, i64)>> {
        let mut marks = Vec::new();
        for (by, name) in self.layout.removals()? {
            let Some(id) = name.strip_suffix(".age") else { continue };
            if !valid_id(id) {
                continue;
            }
            let Ok(bytes) = self.layout.read(&self.layout.removed_dir(&by).join(&name)) else { continue };
            let Some(mark) = self.key.decrypt(&bytes).ok().and_then(|plain| serde_json::from_slice::<RemovalMark>(&plain).ok()) else {
                continue;
            };
            if mark.removed == id && mark.history == self.history && mark.remover.as_deref().is_none_or(|r| r == by) {
                marks.push((by, mark.removed, mark.at_ms));
            }
        }
        Ok(marks)
    }

    fn read_others_with(&self, store: &Store, hlc: &mut Hlc, now_ms: i64, report: &mut Report, removed: &HashSet<String>) -> Result<()> {
        let items: usize = store.conn().query_row("SELECT count(*) FROM task", [], |r| r.get::<_, i64>(0))? as usize;
        for other in self.layout.device_ids()?.into_iter().filter(|d| *d != self.device && !removed.contains(d)) {
            if self.device_file(&other).is_some_and(|f| is_far_ahead(f.active_ms, now_ms)) {
                report.clock_ahead.push(other.clone());
            }
            let key = format!("seen:{other}");
            let mut seen: u64 = store.sync_state(&key)?.and_then(|s| s.parse().ok()).unwrap_or(0);
            let numbers = self.layout.change_numbers(&other)?;
            if let Some(&first) = numbers.first()
                && seen.checked_add(1).is_some_and(|next| first > next)
            {
                // Files this device never read were trimmed. A checkpoint that covers them stands in
                // for them (it is those changes, applied); without one, never merge silently: ask.
                let covering = self
                    .checkpoints()?
                    .into_iter()
                    .filter(|c| c.covers.get(&other).is_some_and(|n| n.saturating_add(1) >= first));
                let mut healed = false;
                for checkpoint in covering {
                    // What it brings counts as applied: undo forgets the steps that came before it.
                    report.applied += self.take_checkpoint(store, &checkpoint, hlc)?;
                    healed = true;
                }
                seen = store.sync_state(&key)?.and_then(|s| s.parse().ok()).unwrap_or(0);
                if !healed || seen.checked_add(1).is_some_and(|next| first > next) {
                    // Waited on quietly at first (the missing files or a checkpoint may still be on
                    // their way); asked about only once the gap has lasted.
                    let since_key = format!("gap_since:{other}");
                    let since = match store.sync_state(&since_key)?.and_then(|s| s.parse::<i64>().ok()) {
                        Some(since) if now_ms >= since => since,
                        _ => {
                            store.set_sync_state(&since_key, &now_ms.to_string())?;
                            now_ms
                        }
                    };
                    if now_ms.saturating_sub(since) >= GAP_PATIENCE_MS {
                        report.paused.get_or_insert(Pause::Returning(ReturnReason::Gap { device: other.clone() }));
                    }
                    continue;
                }
            }
            let since_key = format!("gap_since:{other}");
            if store.sync_state(&since_key)?.is_some() {
                store.conn().execute("DELETE FROM sync_state WHERE key = ?1", [&since_key])?;
            }
            let approved: u64 = store.sync_state(&format!("brake_ok:{other}"))?.and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut removals = 0;
            while let Some(n) = seen.checked_add(1) {
                if numbers.binary_search(&n).is_err() {
                    break;
                }
                let Ok(bytes) = self.layout.read(&self.layout.change_file(&other, n)) else { break };
                let Ok(plain) = self.key.decrypt(&bytes) else {
                    report.unreadable.push((other.clone(), n));
                    break;
                };
                let file = match ChangeFile::from_bytes(&plain) {
                    Ok(file) => file,
                    Err(FormatError::NewerVersion(_)) => {
                        report.paused.get_or_insert(Pause::NewerFormat { device: other.clone() });
                        break;
                    }
                    Err(FormatError::Invalid(_)) => {
                        report.unreadable.push((other.clone(), n));
                        break;
                    }
                };
                if file.history != self.history {
                    break;
                }
                // Bind ciphertext contents to the device directory and sequence number: prevents
                // ciphertext substitution/replay from silently advancing `seen`.
                if file.device != other || file.number != n {
                    report.unreadable.push((other.clone(), n));
                    break;
                }
                removals += count_removals(&file.changes);
                let too_many = removals > BRAKE_ITEMS || (removals >= BRAKE_MIN_SHARE && removals * 4 > items);
                if too_many && approved < n {
                    report.paused.get_or_insert(Pause::MassChange { device: other.clone(), removed: removals });
                    break;
                }
                report.skipped += apply::apply_file(store, &file.changes, hlc, &other, n)?.skipped;
                report.applied += file.changes.len();
                seen = n;
            }
        }
        Ok(())
    }

    fn removed_devices(&self) -> Result<HashSet<String>> {
        Ok(self.removals()?.into_iter().map(|(_, removed, _)| removed).collect())
    }

    /// The first device to see a removal mark deletes the removed device's folder.
    fn forget_removed_with(&self, removed: &HashSet<String>) -> Result<()> {
        for removed in removed {
            if !valid_id(removed) {
                continue;
            }
            let dir = self.layout.device_dir(removed);
            if *removed != self.device && self.layout.is_dir(&dir) {
                self.layout.remove_dir(&dir)?;
            }
        }
        Ok(())
    }

    fn device_file(&self, device: &str) -> Option<DeviceFile> {
        let bytes = self.layout.read(&self.layout.device_file(device)).ok()?;
        let file = DeviceFile::from_bytes(&self.key.decrypt(&bytes).ok()?).ok()?;
        if file.device.as_deref().is_some_and(|d| d != device) || file.history.as_deref().is_some_and(|h| h != self.history) {
            return None;
        }
        Some(file)
    }

    /// Says how far this device has read; written when that changed, or hourly.
    fn write_device_file(&self, store: &Store, now_ms: i64) -> Result<()> {
        let seen = seen_map(store.conn())?;
        let seen_text = serde_json::to_string(&seen)?;
        let last_ms: i64 = store.sync_state("device_file_ms")?.and_then(|s| s.parse().ok()).unwrap_or(0);
        let fresh = store.sync_state("device_file_seen")?.as_deref() == Some(seen_text.as_str())
            && now_ms >= last_ms
            && now_ms.saturating_sub(last_ms) < HOURLY_MS;
        if fresh && self.layout.exists(&self.layout.device_file(&self.device)) {
            return Ok(());
        }
        let file = DeviceFile {
            version: VERSION,
            device: Some(self.device.clone()),
            history: Some(self.history.clone()),
            name: self.name.clone(),
            active_ms: now_ms,
            seen,
        };
        self.layout.write(&self.layout.device_file(&self.device), &self.key.encrypt(&file.to_bytes())?)?;
        store.set_sync_state("device_file_ms", &now_ms.to_string())?;
        store.set_sync_state("device_file_seen", &seen_text)?;
        Ok(())
    }

    fn write_checkpoint(&self, store: &Store) -> Result<()> {
        let (tombstones, pending, covers, items) = store.in_read_tx(|| {
            let conn = store.conn();
            let tomb_rows: Vec<(String, String)> = conn
                .prepare("SELECT uid, stamp FROM tombstone")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let tombstones: BTreeMap<String, Stamp> = tomb_rows
                .into_iter()
                .filter_map(|(uid, stamp)| Some((uid, stamp.parse().ok()?)))
                .collect();
            let pending_rows: Vec<String> = conn
                .prepare("SELECT line FROM pending ORDER BY seq")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let pending: Vec<Change> = pending_rows
                .into_iter()
                .filter_map(|line| serde_json::from_str(&line).ok())
                .collect();
            let mut covers = seen_map(conn)?;
            covers.insert(self.device.clone(), written(store)?);
            let items = apply::items(store)?;
            Ok((tombstones, pending, covers, items))
        })?;
        let checkpoint = Checkpoint {
            version: VERSION,
            history: self.history.clone(),
            device: self.device.clone(),
            covers,
            items,
            tombstones,
            pending,
        };
        self.layout.write(&self.layout.checkpoint(&self.device), &self.key.encrypt(&checkpoint.to_bytes())?)?;
        Ok(())
    }
}

/// A removal mark's contents (`devices/<remover>/removed/<removed>.age`).
#[derive(serde::Serialize, serde::Deserialize)]
struct RemovalMark {
    version: u32,
    history: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remover: Option<String>,
    removed: String,
    at_ms: i64,
}

/// The shared history's id as sealed with the folder's key (`history.age`), if it is there.
pub fn sealed_history(layout: &Layout, key: &FolderKey) -> Option<String> {
    let plain = key.decrypt(&layout.read(&layout.sealed_history()).ok()?).ok()?;
    Some(String::from_utf8(plain).ok()?.trim().to_string())
}

/// Writes the shared history's id: sealed with the folder's key (the one trusted), and in plain
/// text as a note for people and tools.
pub fn seal_history(layout: &Layout, key: &FolderKey, history: &str) -> Result<()> {
    layout.write(&layout.sealed_history(), &key.encrypt(history.as_bytes())?)?;
    layout.write(&layout.history(), history.as_bytes())?;
    Ok(())
}

/// This device's clock, continuing from the last stamp it saved.
fn clock(store: &Store, device: &str) -> Result<Hlc> {
    let saved: Option<Stamp> = store.sync_state("clock")?.and_then(|s| s.parse().ok());
    Ok(Hlc::new(device, saved))
}

/// The last of this device's batches written to the folder.
fn written(store: &Store) -> Result<u64> {
    Ok(store.sync_state("written")?.and_then(|s| s.parse().ok()).unwrap_or(0))
}

fn seen_map(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let rows: Vec<(String, String)> = conn
        .prepare("SELECT substr(key, 6), value FROM sync_state WHERE key LIKE 'seen:%'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(device, n)| Some((device, n.parse().ok()?))).collect())
}

/// Deletions, and to-dos moved to the Trash, completed or canceled.
fn count_removals(changes: &[Change]) -> usize {
    changes
        .iter()
        .filter(|c| c.kind == Kind::Task)
        .filter(|c| {
            c.op == Op::Delete
                || c.fields.get("trashed").is_some_and(|v| v.as_i64() == Some(1) || v.as_bool() == Some(true))
                || c.fields.get("status").and_then(Value::as_i64).is_some_and(|s| s != 0)
        })
        .count()
}

fn entity_kind(entity: &str) -> Option<Kind> {
    Some(match entity {
        "task" => Kind::Task,
        "area" => Kind::Area,
        "tag" => Kind::Tag,
        "checklist" => Kind::Checklist,
        "link" => Kind::Link,
        _ => return None,
    })
}

/// The outbox as changes, one item at a time: what exists now is sent (a create with every field,
/// or the fields that changed); what is gone, as a delete. omatodo's automatic changes are stamped
/// from what caused them, so a person's edit elsewhere always wins.
fn compose(conn: &Connection, rows: &[OutboxRow], hlc: &mut Hlc, now_ms: i64) -> Result<Vec<Change>> {
    let mut order: Vec<(&str, &str)> = Vec::new();
    let mut groups: HashMap<(&str, &str), Vec<&OutboxRow>> = HashMap::new();
    for row in rows {
        if let Some(uid) = row.uid.as_deref() {
            let key = (row.entity.as_str(), uid);
            groups
                .entry(key)
                .or_insert_with(|| {
                    order.push(key);
                    Vec::new()
                })
                .push(row);
        }
    }
    let mut changes = Vec::new();
    for (entity, uid) in order {
        let Some(kind) = entity_kind(entity) else { continue };
        let Some(group) = groups.get(&(entity, uid)) else { continue };
        let derived = group.iter().all(|r| r.derived);
        let stamp = |hlc: &mut Hlc, conn: &Connection| -> Result<Stamp> {
            if derived { Ok(derived_from(&cause(conn, kind, uid)?)) } else { Ok(hlc.next(now_ms)) }
        };
        if kind == Kind::Link {
            let present = link_present(conn, uid)?;
            let fields = Map::from_iter([(PRESENT.to_string(), json!(present))]);
            changes.push(Change { stamp: stamp(hlc, conn)?, uid: uid.to_string(), kind, op: Op::Update, fields, base_notes: None });
            continue;
        }
        let table = apply::table_of(kind);
        let Some(id) = apply::id_of(conn, table, uid)? else {
            if group.iter().any(|r| r.op == "delete") {
                changes.push(Change { stamp: stamp(hlc, conn)?, uid: uid.to_string(), kind, op: Op::Delete, fields: Map::new(), base_notes: None });
            }
            continue;
        };
        let now = apply::fields_now(conn, table, id)?;
        if group.iter().any(|r| r.op == "create") {
            changes.push(Change { stamp: stamp(hlc, conn)?, uid: uid.to_string(), kind, op: Op::Create, fields: now, base_notes: None });
            continue;
        }
        let mut person_fields: HashSet<&str> = HashSet::new();
        for row in group {
            if !row.derived
                && let Some(field) = row.field.as_deref()
            {
                person_fields.insert(super::format::field_name(field));
            }
        }
        // Fields a person changed go out now; fields only omatodo changed go out as consequences.
        for automatic in [false, true] {
            let mut fields = Map::new();
            for row in group {
                let Some(field) = row.field.as_deref() else { continue };
                let field = super::format::field_name(field);
                let by_person = person_fields.contains(field);
                if by_person != automatic
                    && let Some(value) = now.get(field)
                {
                    fields.insert(field.to_string(), value.clone());
                }
            }
            if fields.is_empty() {
                continue;
            }
            let base_notes = if fields.contains_key("notes") {
                group.iter().find(|r| r.field.as_deref() == Some("notes")).and_then(|r| r.old.clone())
            } else {
                None
            };
            let stamp = if automatic { derived_from(&cause(conn, kind, uid)?) } else { hlc.next(now_ms) };
            changes.push(Change { stamp, uid: uid.to_string(), kind, op: Op::Update, fields, base_notes });
        }
    }
    Ok(changes)
}

/// What an automatic change follows from: for a repeat's copy, its template's latest change; for
/// anything else, the item's latest change before this one.
fn cause(conn: &Connection, kind: Kind, uid: &str) -> Result<Stamp> {
    let latest = |uid: &str| -> Result<Option<Stamp>> {
        let stamps: Vec<String> = conn
            .prepare("SELECT stamp FROM field_stamp WHERE uid = ?1")?
            .query_map([uid], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(stamps.iter().filter_map(|s| s.parse::<Stamp>().ok()).max())
    };
    let owner = match kind {
        Kind::Link => uid.split_once(':').map(|(task, _)| task.to_string()),
        Kind::Checklist => conn
            .query_row("SELECT t.uid FROM checklist_item c JOIN task t ON t.id = c.task_id WHERE c.uid = ?1", [uid], |r| r.get(0))
            .optional()?,
        _ => Some(uid.to_string()),
    };
    let Some(owner) = owner else { return Ok(Stamp { ms: 0, counter: 0, device: String::new(), derived: false }) };
    let template: Option<String> = conn
        .query_row("SELECT t.uid FROM task c JOIN task t ON t.id = c.repeat_template_id WHERE c.uid = ?1", [&owner], |r| r.get(0))
        .optional()?;
    let stamp = match template {
        Some(template) => latest(&template)?.or(latest(&owner)?),
        None => latest(&owner)?,
    };
    Ok(stamp.unwrap_or(Stamp { ms: 0, counter: 0, device: String::new(), derived: false }))
}

fn link_present(conn: &Connection, uid: &str) -> Result<bool> {
    let Some((task, tag)) = uid.split_once(':') else { return Ok(false) };
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_tag l JOIN task t ON t.id = l.task_id JOIN tag g ON g.id = l.tag_id WHERE t.uid = ?1 AND g.uid = ?2)",
        [task, tag],
        |r| r.get(0),
    )?)
}

/// Records this device's own change as the newest it knows: field stamps, and deletions.
fn remember_own(conn: &Connection, change: &Change) -> Result<()> {
    match change.op {
        Op::Delete => apply::bury(conn, &change.uid, &change.stamp)?,
        _ => {
            for field in change.fields.keys() {
                apply::set_stamp(conn, &change.uid, field, &change.stamp)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use crate::store::NewTask;
    use crate::sync::folder::write_atomic;
    use tempfile::TempDir;

    const T: i64 = 1_791_676_800_000;

    struct Folder {
        _dir: TempDir,
        layout: Layout,
        secret: String,
    }

    fn folder() -> Folder {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().join("omatodo-sync"));
        write_atomic(&layout.history(), b"H1").unwrap();
        Folder { _dir: dir, layout, secret: FolderKey::generate().to_secret() }
    }

    fn device(folder: &Folder, id: &str) -> (Store, Engine) {
        let store = Store::in_memory().unwrap();
        store.set_sync_state("capture", "1").unwrap();
        let key = FolderKey::from_secret(&folder.secret).unwrap();
        (store, Engine::new(folder.layout.clone(), key, id, "H1", id))
    }

    fn add(store: &Store, title: &str) -> i64 {
        store.insert(NewTask { title: title.into(), now: 100, ..NewTask::default() }).unwrap()
    }

    fn titles(store: &Store) -> Vec<String> {
        let mut t: Vec<String> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
        t.sort();
        t
    }

    #[test]
    fn two_devices_meet_in_a_folder() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        add(&a, "Call mom");
        assert_eq!(ea.sync_once(&a, T).unwrap().sent, 1);
        assert_eq!(eb.sync_once(&b, T + 1000).unwrap().applied, 1);
        assert_eq!(titles(&b), ["Call mom"]);
        let id = b.all_tasks().unwrap()[0].id;
        b.update_title(id, "Call dad", 200).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        ea.sync_once(&a, T + 3000).unwrap();
        assert_eq!(titles(&a), ["Call dad"]);
        assert!(f.layout.device_file("A").exists() && f.layout.device_file("B").exists());
    }

    #[test]
    fn crash_at_any_write_step_loses_nothing() {
        for step in [1, 2] {
            let f = folder();
            let (a, mut ea) = device(&f, "A");
            let (b, mut eb) = device(&f, "B");
            add(&a, "Call mom");
            ea.fail_after = Some(step);
            let _ = ea.sync_once(&a, T);
            assert!(a.outbox().unwrap().is_empty(), "step {step}: the changes are stamped and kept, not in the outbox");
            ea.fail_after = None;
            ea.sync_once(&a, T + 1000).unwrap();
            assert_eq!(f.layout.change_numbers("A").unwrap(), [1], "step {step}: the same file, not a second one");
            eb.sync_once(&b, T + 2000).unwrap();
            assert_eq!(titles(&b), ["Call mom"], "step {step}");
        }
    }

    #[test]
    fn files_wait_for_a_gap() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        for (n, title) in ["One", "Two", "Three"].iter().enumerate() {
            add(&a, title);
            ea.sync_once(&a, T + n as i64 * 1000).unwrap();
        }
        let second = f.layout.change_file("A", 2);
        let bytes = std::fs::read(&second).unwrap();
        std::fs::remove_file(&second).unwrap();
        eb.sync_once(&b, T + 5000).unwrap();
        assert_eq!(titles(&b), ["One"], "file 3 waits for file 2");
        write_atomic(&second, &bytes).unwrap();
        eb.sync_once(&b, T + 6000).unwrap();
        assert_eq!(titles(&b), ["One", "Three", "Two"]);
    }

    #[test]
    fn files_from_another_history_are_ignored() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        ea.history = "Old".into();
        add(&a, "From the old list");
        ea.sync_once(&a, T).unwrap();
        eb.sync_once(&b, T + 1000).unwrap();
        assert!(titles(&b).is_empty());
    }

    #[test]
    fn half_synced_file_is_retried() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        add(&a, "Call mom");
        ea.sync_once(&a, T).unwrap();
        let path = f.layout.change_file("A", 1);
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        let report = eb.sync_once(&b, T + 1000).unwrap();
        assert_eq!(report.unreadable, [("A".to_string(), 1)]);
        assert!(titles(&b).is_empty(), "never applied in part");
        std::fs::write(&path, &whole).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        assert_eq!(titles(&b), ["Call mom"]);
    }

    #[test]
    fn unreadable_file_is_counted_not_applied() {
        let f = folder();
        let (b, mut eb) = device(&f, "B");
        write_atomic(&f.layout.change_file("A", 1), b"garbage").unwrap();
        let report = eb.sync_once(&b, T).unwrap();
        assert_eq!(report.unreadable, [("A".to_string(), 1)]);
        assert_eq!(report.applied, 0);
    }

    #[test]
    fn trims_only_what_every_device_read() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        let (c, mut ec) = device(&f, "C");
        eb.sync_once(&b, T).unwrap();
        ec.sync_once(&c, T).unwrap();
        add(&a, "Call mom");
        ea.sync_once(&a, T + 1000).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        assert_eq!(ea.trim(&a, T + 3000).unwrap(), 0, "C hasn't read it");
        assert_eq!(f.layout.change_numbers("A").unwrap(), [1]);
        ec.sync_once(&c, T + 4000).unwrap();
        assert_eq!(ea.trim(&a, T + 5000).unwrap(), 1);
        assert!(f.layout.change_numbers("A").unwrap().is_empty());
        assert!(f.layout.checkpoint("A").exists(), "a checkpoint before anything is deleted");
    }

    #[test]
    fn new_device_starts_from_a_checkpoint() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        eb.sync_once(&b, T).unwrap();
        let id = add(&a, "Call mom");
        a.set_task_tags(id, &["Calls".to_string()]).unwrap();
        ea.sync_once(&a, T + 1000).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        ea.trim(&a, T + 3000).unwrap();
        add(&a, "Buy milk");
        ea.sync_once(&a, T + 4000).unwrap();
        let (c, mut ec) = device(&f, "C");
        assert!(ec.start_from_checkpoint(&c).unwrap());
        ec.sync_once(&c, T + 5000).unwrap();
        assert_eq!(titles(&c), ["Buy milk", "Call mom"]);
        assert_eq!(c.task_tag_links().unwrap().len(), 1, "tags come along");
    }

    #[test]
    fn a_gap_a_checkpoint_covers_heals_itself() {
        // C starts from B's old checkpoint; A has since trimmed further (C wasn't listed yet).
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        eb.sync_once(&b, T).unwrap();
        add(&a, "One");
        ea.sync_once(&a, T + 1000).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        eb.trim(&b, T + 2500).unwrap();
        add(&b, "From B");
        eb.sync_once(&b, T + 2600).unwrap();
        eb.trim(&b, T + 2700).unwrap();
        add(&a, "Two");
        ea.sync_once(&a, T + 3000).unwrap();
        eb.sync_once(&b, T + 4000).unwrap();
        assert!(ea.trim(&a, T + 5000).unwrap() > 0, "A trimmed what B read");
        let (c, mut ec) = device(&f, "C");
        assert!(ec.start_from_checkpoint(&c).unwrap());
        let report = ec.sync_once(&c, T + 6000).unwrap();
        assert_eq!(report.paused, None, "no question: the checkpoints cover everything trimmed");
        assert_eq!(titles(&c), ["From B", "One", "Two"]);
    }

    #[test]
    fn what_a_checkpoint_brings_is_counted() {
        // A round that heals a gap with a checkpoint reports what it brought, so both apps forget
        // the undo steps that came before it (undo would otherwise send those items back).
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        add(&a, "One");
        ea.sync_once(&a, T).unwrap();
        ea.write_checkpoint(&a).unwrap();
        let (c, ec) = device(&f, "C");
        let checkpoint = ec.checkpoints().unwrap().pop().expect("A's checkpoint");
        let mut hlc = clock(&c, "C").unwrap();
        assert_eq!(ec.take_checkpoint(&c, &checkpoint, &mut hlc).unwrap(), 1);
        assert_eq!(ec.take_checkpoint(&c, &checkpoint, &mut hlc).unwrap(), 0, "nothing new the second time");
    }

    #[test]
    fn a_checkpoint_carries_changes_still_waiting() {
        // X gets Y's rename of a to-do before Z's create of it (the rename waits), then writes a
        // checkpoint covering Y's file. A device starting from it must still get the rename.
        let f = folder();
        let (z, mut ez) = device(&f, "Z");
        let (y, mut ey) = device(&f, "Y");
        let (x, mut ex) = device(&f, "X");
        add(&z, "Call mom");
        ez.sync_once(&z, T).unwrap();
        ey.sync_once(&y, T + 1000).unwrap();
        let id = y.all_tasks().unwrap()[0].id;
        y.update_title(id, "Call dad", 200).unwrap();
        ey.sync_once(&y, T + 2000).unwrap();
        let hidden = f.layout.root.join("hidden-z");
        fs::rename(f.layout.device_dir("Z"), &hidden).unwrap();
        ex.sync_once(&x, T + 3000).unwrap();
        fs::rename(&hidden, f.layout.device_dir("Z")).unwrap();
        ex.write_checkpoint(&x).unwrap();
        let (l, mut el) = device(&f, "L");
        assert!(el.start_from_checkpoint(&l).unwrap());
        el.sync_once(&l, T + 4000).unwrap();
        ex.sync_once(&x, T + 5000).unwrap();
        assert_eq!(titles(&x), ["Call dad"]);
        assert_eq!(titles(&l), ["Call dad"], "the waiting rename travels in the checkpoint");
    }

    /// C arrives after A's first file is gone, with no checkpoint covering it; the missing file's
    /// bytes are kept for a late delivery.
    fn gap_folder() -> (Folder, (Store, Engine), (Store, Engine), Vec<u8>) {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        add(&a, "One");
        ea.sync_once(&a, T).unwrap();
        add(&a, "Two");
        ea.sync_once(&a, T + 1000).unwrap();
        let first = fs::read(f.layout.change_file("A", 1)).unwrap();
        fs::remove_file(f.layout.change_file("A", 1)).unwrap();
        let c = device(&f, "C");
        (f, (a, ea), c, first)
    }

    #[test]
    fn a_short_gap_waits_quietly() {
        let (_f, _a, (c, mut ec), _) = gap_folder();
        assert_eq!(ec.sync_once(&c, T + 2000).unwrap().paused, None, "nothing asked yet");
        assert!(titles(&c).is_empty(), "A's later files wait behind the gap");
        assert_eq!(ec.sync_once(&c, T + 2000 + GAP_PATIENCE_MS - 60_000).unwrap().paused, None);
    }

    #[test]
    fn a_lasting_gap_asks() {
        let (_f, _a, (c, mut ec), _) = gap_folder();
        ec.sync_once(&c, T + 2000).unwrap();
        let report = ec.sync_once(&c, T + 2000 + GAP_PATIENCE_MS).unwrap();
        assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::Gap { device: "A".into() })));
    }

    #[test]
    fn a_gap_that_heals_starts_patience_over() {
        let (f, (a, mut ea), (c, mut ec), first) = gap_folder();
        ec.sync_once(&c, T + 2000).unwrap();
        // The missing file arrives late (a sync tool delivering out of order): everything applies.
        fs::write(f.layout.change_file("A", 1), first).unwrap();
        assert_eq!(ec.sync_once(&c, T + 4000).unwrap().paused, None);
        assert_eq!(titles(&c), ["One", "Two"], "the gap closed");
        // A new gap much later is waited on afresh, not asked about at once.
        add(&a, "Three");
        ea.sync_once(&a, T + 3 * GAP_PATIENCE_MS).unwrap();
        add(&a, "Four");
        ea.sync_once(&a, T + 3 * GAP_PATIENCE_MS + 1000).unwrap();
        for n in 1..=3 {
            fs::remove_file(f.layout.change_file("A", n)).unwrap();
        }
        assert_eq!(ec.sync_once(&c, T + 3 * GAP_PATIENCE_MS + 2000).unwrap().paused, None);
    }

    fn theme(current: &str, accent: &str) -> ThemeFile {
        let palette = BTreeMap::from([("accent".to_string(), accent.to_string()), ("background".to_string(), "#000000".to_string())]);
        ThemeFile { version: VERSION, current: Some(current.into()), palettes: BTreeMap::from([(current.to_string(), palette)]) }
    }

    #[test]
    fn theme_is_written_only_when_changed() {
        let f = folder();
        let (a, ea) = device(&f, "A");
        assert!(ea.publish_theme(&a, &theme("nord", "#88c0d0")).unwrap());
        assert!(f.layout.theme_file("A").exists());
        assert!(!ea.publish_theme(&a, &theme("nord", "#88c0d0")).unwrap(), "unchanged: nothing written");
        assert!(ea.publish_theme(&a, &theme("nord", "#81a1c1")).unwrap());
    }

    #[test]
    fn theme_is_not_written_without_the_folder() {
        let f = folder();
        let (a, ea) = device(&f, "A");
        let moved = f.layout.root.with_file_name("elsewhere");
        fs::rename(&f.layout.root, &moved).unwrap();
        assert!(!ea.publish_theme(&a, &theme("nord", "#88c0d0")).unwrap());
        assert!(!f.layout.root.exists(), "an unmounted folder is not recreated");
    }

    #[test]
    fn a_write_cut_off_long_ago_leaves_no_temporary_file() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        add(&a, "x");
        ea.sync_once(&a, T).unwrap();
        eb.sync_once(&b, T).unwrap();
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 3600);
        let file = |dir: std::path::PathBuf, name: &str, old: bool| {
            let path = dir.join(name);
            fs::write(&path, b"half").unwrap();
            if old {
                fs::File::options().write(true).open(&path).unwrap().set_modified(long_ago).unwrap();
            }
            path
        };
        let stale = file(f.layout.device_dir("A"), ".tmp-changes-000009.age-123", true);
        let writing = file(f.layout.device_dir("A"), ".tmp-changes-000010.age-456", false);
        let theirs = file(f.layout.device_dir("B"), ".tmp-changes-000001.age-789", true);
        ea.sync_once(&a, T + 1000).unwrap();
        assert!(!stale.exists(), "its own, cut off hours ago: removed");
        assert!(writing.exists(), "a recent one may be another process's write in progress");
        assert!(theirs.exists(), "another device's files are its own to clean");
    }

    #[test]
    fn themes_are_read_from_every_device() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        let (p, ep) = device(&f, "Phone");
        ea.publish_theme(&a, &theme("nord", "#88c0d0")).unwrap();
        ea.sync_once(&a, T).unwrap();
        eb.publish_theme(&b, &theme("gruvbox", "#d79921")).unwrap();
        eb.sync_once(&b, T + 5000).unwrap();
        let mut found = ep.themes();
        found.sort_by(|x, y| x.0.cmp(&y.0));
        let names: Vec<(&str, Option<&str>, i64)> = found.iter().map(|(d, ms, t)| (d.as_str(), t.current.as_deref(), *ms)).collect();
        assert_eq!(names, [("A", Some("nord"), T), ("B", Some("gruvbox"), T + 5000)]);
        let _ = p;
    }

    #[test]
    fn an_unknown_file_in_a_device_folder_is_ignored() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        add(&a, "Call mom");
        ea.sync_once(&a, T).unwrap();
        ea.publish_theme(&a, &theme("nord", "#88c0d0")).unwrap();
        write_atomic(&f.layout.device_dir("A").join("from-a-newer-omatodo.age"), b"?").unwrap();
        let report = eb.sync_once(&b, T + 1000).unwrap();
        assert_eq!((report.paused, report.unreadable.len()), (None, 0));
        assert_eq!(titles(&b), ["Call mom"]);
    }

    #[test]
    fn mass_change_pauses() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        let ids: Vec<i64> = (0..60).map(|n| add(&a, &format!("Item {n}"))).collect();
        ea.sync_once(&a, T).unwrap();
        eb.sync_once(&b, T + 1000).unwrap();
        for id in ids {
            a.set_trashed(id, true, 300).unwrap();
        }
        a.empty_trash().unwrap();
        ea.sync_once(&a, T + 2000).unwrap();
        let report = eb.sync_once(&b, T + 3000).unwrap();
        assert_eq!(report.paused, Some(Pause::MassChange { device: "A".into(), removed: 60 }));
        assert_eq!(titles(&b).len(), 60, "nothing removed yet");
        eb.approve_mass_change(&b, "A").unwrap();
        eb.sync_once(&b, T + 4000).unwrap();
        assert!(titles(&b).is_empty());
    }

    #[test]
    fn small_lists_never_pause() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        let ids: Vec<i64> = (0..4).map(|n| add(&a, &format!("Item {n}"))).collect();
        ea.sync_once(&a, T).unwrap();
        eb.sync_once(&b, T + 1000).unwrap();
        a.set_trashed(ids[0], true, 300).unwrap();
        a.set_trashed(ids[1], true, 300).unwrap();
        ea.sync_once(&a, T + 2000).unwrap();
        assert_eq!(eb.sync_once(&b, T + 3000).unwrap().paused, None);
    }

    #[test]
    fn missing_folder_keeps_outbox() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        let moved = f.layout.root.with_file_name("elsewhere");
        std::fs::rename(&f.layout.root, &moved).unwrap();
        add(&a, "Call mom");
        assert_eq!(ea.sync_once(&a, T).unwrap().paused, Some(Pause::FolderMissing));
        assert!(!f.layout.root.exists(), "a missing folder is never made again by omatodo");
        std::fs::rename(&moved, &f.layout.root).unwrap();
        ea.sync_once(&a, T + 1000).unwrap();
        eb.sync_once(&b, T + 2000).unwrap();
        assert_eq!(titles(&b), ["Call mom"]);
    }

    #[test]
    fn newer_format_stops() {
        let f = folder();
        let (b, mut eb) = device(&f, "B");
        let key = FolderKey::from_secret(&f.secret).unwrap();
        let file = crate::sync::format::ChangeFile { version: 2, history: "H1".into(), device: "A".into(), number: 1, changes: vec![] };
        write_atomic(&f.layout.change_file("A", 1), &key.encrypt(&file.to_bytes()).unwrap()).unwrap();
        let report = eb.sync_once(&b, T).unwrap();
        assert_eq!(report.paused, Some(Pause::NewerFormat { device: "A".into() }));
    }

    #[test]
    fn stamps_survive_a_restart() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        add(&a, "One");
        ea.sync_once(&a, T).unwrap();
        let (_, mut again) = device(&f, "A");
        add(&a, "Two");
        again.sync_once(&a, T - 60_000).unwrap();
        let key = FolderKey::from_secret(&f.secret).unwrap();
        let read = |n| crate::sync::format::ChangeFile::from_bytes(&key.decrypt(&std::fs::read(f.layout.change_file("A", n)).unwrap()).unwrap()).unwrap();
        assert!(read(2).changes[0].stamp > read(1).changes[0].stamp, "the clock went back; stamps didn't");
    }

    #[test]
    fn removed_device_is_told() {
        let f = folder();
        let (b, mut eb) = device(&f, "B");
        let (_, ea) = device(&f, "A");
        ea.mark_removed("B", 1_791_676_800_000).unwrap();
        let report = eb.sync_once(&b, T).unwrap();
        assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::Removed { by: "A".into(), at_ms: 1_791_676_800_000 })));
    }

    #[test]
    fn a_removal_without_the_folder_key_changes_nothing() {
        // Anyone who can write in the synced folder could drop a plain file; only a device with
        // the folder's key can remove another.
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        ea.sync_once(&a, T).unwrap();
        eb.sync_once(&b, T).unwrap();
        write_atomic(&f.layout.removed_dir("A").join("B"), b"1791676800000").unwrap();
        write_atomic(&f.layout.removed_dir("A").join("B.age"), b"not encrypted").unwrap();
        assert_eq!(eb.sync_once(&b, T + 1000).unwrap().paused, None);
        ea.sync_once(&a, T + 1000).unwrap();
        assert!(f.layout.is_dir(&f.layout.device_dir("B")), "B's folder stays");
    }

    #[test]
    fn only_a_sealed_history_says_another_list_is_shared() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        ea.sync_once(&a, T).unwrap();
        write_atomic(&f.layout.history(), b"Forged").unwrap();
        assert_eq!(ea.sync_once(&a, T + 1000).unwrap().paused, None, "the plain file is only a note");
        let key = FolderKey::from_secret(&f.secret).unwrap();
        write_atomic(&f.layout.sealed_history(), &key.encrypt(b"H2").unwrap()).unwrap();
        assert_eq!(ea.sync_once(&a, T + 2000).unwrap().paused, Some(Pause::Returning(ReturnReason::NewHistory)));
    }

    #[test]
    fn swapped_change_file_is_rejected_without_advancing_seen() {
        let f = folder();
        let (a, mut ea) = device(&f, "A");
        let (b, mut eb) = device(&f, "B");
        add(&a, "Real");
        ea.sync_once(&a, T).unwrap();
        let raw = std::fs::read(f.layout.change_file("A", 1)).unwrap();
        // Copy A's file #1 as A's file #2 and as C's file #1 (ciphertext substitution).
        write_atomic(&f.layout.change_file("A", 2), &raw).unwrap();
        write_atomic(&f.layout.change_file("C", 1), &raw).unwrap();
        let report = eb.sync_once(&b, T + 1000).unwrap();
        assert_eq!(titles(&b), ["Real"]);
        assert!(report.unreadable.contains(&("A".to_string(), 2)));
        assert!(report.unreadable.contains(&("C".to_string(), 1)));
        assert_eq!(b.sync_state("seen:A").unwrap().as_deref(), Some("1"));
        assert_eq!(b.sync_state("seen:C").unwrap(), None);
    }

    #[test]
    fn path_traversal_device_ids_are_rejected() {
        assert!(!super::super::folder::valid_id(""));
        assert!(!super::super::folder::valid_id("."));
        assert!(!super::super::folder::valid_id(".."));
        assert!(!super::super::folder::valid_id("../evil"));
        assert!(!super::super::folder::valid_id("a/b"));
        assert!(super::super::folder::valid_id("Device_1-ok"));
    }
}
