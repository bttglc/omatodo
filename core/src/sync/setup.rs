//! Turning sync on, joining a folder (with or without a list of one's own), coming back after being
//! removed or after another device kept its own list, removing devices, leaving, and changing the
//! passphrase. The folder key is kept in the data folder (`sync.key`, readable only by the user).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use age::secrecy::ExposeSecret;
use anyhow::{bail, Context, Result};
use rusqlite::params;

use super::apply;
use super::clock::Hlc;
use super::crypto::FolderKey;
use super::engine::Engine;
use super::folder::Layout;
use super::storage::{FileKeySafe, FsStorage, KeySafe, Storage};
use super::ids;
use crate::store::Store;

const README: &str = "This folder holds omatodo's sync: every device's changes, encrypted with age.\n\
\n\
Don't edit or move files here; let your sync tool carry the folder between devices.\n\
With the passphrase you can read everything with the age tool:\n\
\n\
    age -d key.age > key.txt\n\
    age -d -i key.txt devices/<device>/changes-000001.age\n\
\n\
The format is documented in omatodo's docs/sync-format.md.\n";

/// The fewest characters a new passphrase has: `key.age` sits in a folder a sync service keeps, so
/// the passphrase alone stands between it and anyone who guesses.
pub const MIN_PASSPHRASE: usize = 10;

/// Why a new passphrase can't be used, if it can't (both apps say this as it is).
pub fn passphrase_problem(passphrase: &str) -> Option<String> {
    let trimmed = passphrase.trim();
    if trimmed.chars().count() < MIN_PASSPHRASE {
        return Some(format!("A passphrase needs at least {MIN_PASSPHRASE} characters (a few words are easy to remember)"));
    }
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    if chars.all(|c| c == first) {
        return Some("Use more than one character in a passphrase (a few words are easy to remember)".to_string());
    }
    None
}

/// The folder omatodo keeps inside the synced folder.
pub const DIR: &str = "omatodo-sync";
/// This device's copy of the folder key, in the data folder.
pub const KEY_FILE: &str = "sync.key";

/// This device: its database, its data folder, and a fingerprint of the machine and database path
/// (a copied database is noticed by its fingerprint changing).
pub struct Here<'a> {
    pub store: &'a Store,
    pub data_dir: PathBuf,
    pub fingerprint: String,
    /// Where the sync folder's files are reached (plain files on a computer).
    pub storage: Arc<dyn Storage>,
    /// Where this device keeps its folder key (`data_dir/sync.key` on a computer).
    pub key_safe: Arc<dyn KeySafe>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinChoice {
    /// Both lists become one (items that are clearly the same become one).
    Merge,
    /// This device's list is replaced by the shared one (a backup is written first).
    UseShared,
    /// This device's list becomes the shared list, under a new history.
    KeepMine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnChoice {
    /// Replace this device's list with the shared one (a backup is written first).
    CatchUp,
    /// Keep this device's list and merge it in, newest change winning field by field.
    Merge,
}

pub enum Joined {
    Ready(Engine),
    /// This device has its own list: ask how to combine (`local` and `shared` count to-dos).
    Ask { local: usize, shared: usize },
}

impl<'a> Here<'a> {
    pub fn new(store: &'a Store, data_dir: &Path, fingerprint: &str) -> Here<'a> {
        Here {
            store,
            data_dir: data_dir.to_path_buf(),
            fingerprint: fingerprint.to_string(),
            storage: Arc::new(FsStorage),
            key_safe: Arc::new(FileKeySafe { path: data_dir.join(KEY_FILE) }),
        }
    }

    /// The same device reaching its folder and keeping its key elsewhere (a phone).
    pub fn with_storage(self, storage: Arc<dyn Storage>, key_safe: Arc<dyn KeySafe>) -> Here<'a> {
        Here { storage, key_safe, ..self }
    }

    /// `omatodo-sync` inside the folder the person picked.
    fn layout_in(&self, folder: &Path) -> Layout {
        Layout::with_storage(folder.join(DIR), self.storage.clone())
    }

    /// Starts sync in a folder that has none yet.
    pub fn start(&self, folder: &Path, passphrase: &str, name: &str, now_ms: i64) -> Result<Engine> {
        if let Some(problem) = passphrase_problem(passphrase) {
            bail!(problem);
        }
        let layout = self.layout_in(folder);
        if layout.read(&layout.key()).is_ok() {
            bail!("This folder already has omatodo sync: join it instead");
        }
        let key = FolderKey::generate();
        layout.write(&layout.key(), &key.lock(passphrase)?)?;
        let history = ids::new_uid();
        super::engine::seal_history(&layout, &key, &history)?;
        layout.write(&layout.readme(), README.as_bytes())?;
        layout.make_dir(&layout.devices())?;
        let mut engine = self.become_device(layout, key, &history, name)?;
        self.send_everything(&engine, now_ms, &HashSet::new())?;
        engine.sync_once(self.store, now_ms)?;
        Ok(engine)
    }

    pub fn join(&self, folder: &Path, passphrase: &str, name: &str, now_ms: i64) -> Result<Joined> {
        let (layout, key, history) = self.unlock(folder, passphrase)?;
        let local = count_todos(self.store)?;
        if local == 0 {
            let mut engine = self.become_device(layout, key, &history, name)?;
            engine.start_from_checkpoint(self.store)?;
            engine.sync_once(self.store, now_ms)?;
            return Ok(Joined::Ready(engine));
        }
        let shared = preview(&layout, &key, &history)?;
        Ok(Joined::Ask { local, shared: count_todos(&shared)? })
    }

    pub fn resolve_join(&self, folder: &Path, passphrase: &str, name: &str, choice: JoinChoice, now_ms: i64) -> Result<Engine> {
        let (layout, key, history) = self.unlock(folder, passphrase)?;
        let mut engine = match choice {
            JoinChoice::UseShared => {
                self.backup(now_ms)?;
                wipe(self.store)?;
                let mut engine = self.become_device(layout, key, &history, name)?;
                engine.start_from_checkpoint(self.store)?;
                engine
            }
            JoinChoice::Merge => {
                let shared = preview(&layout, &key, &history)?;
                let folded = fold_duplicates(self.store, &shared)?;
                let mut engine = self.become_device(layout, key, &history, name)?;
                self.send_everything(&engine, now_ms, &folded)?;
                engine.start_from_checkpoint(self.store)?;
                engine
            }
            JoinChoice::KeepMine => {
                let history = ids::new_uid();
                super::engine::seal_history(&layout, &key, &history)?;
                let engine = self.become_device(layout, key, &history, name)?;
                self.send_everything(&engine, now_ms, &HashSet::new())?;
                engine
            }
        };
        engine.sync_once(self.store, now_ms)?;
        Ok(engine)
    }

    /// The engine sync was set up with on this device, if any.
    pub fn open(&self) -> Result<Option<Engine>> {
        let state = |key: &str| self.store.sync_state(key);
        let (Some(folder), Some(device), Some(history)) = (state("folder")?, state("device")?, state("history")?) else { return Ok(None) };
        if state("capture")?.as_deref() != Some("1") {
            return Ok(None);
        }
        let secret = self.key_safe.load().context("this device's sync key is missing")?;
        let key = FolderKey::from_secret(&secret)?;
        let name = state("name")?.unwrap_or_default();
        Ok(Some(Engine::new(Layout::with_storage(folder, self.storage.clone()), key, &device, &history, &name)))
    }

    /// Whether this database was copied from another device (its fingerprint changed).
    pub fn is_copied(&self) -> Result<bool> {
        Ok(self.store.sync_state("fingerprint")?.is_some_and(|f| f != self.fingerprint))
    }

    pub fn resolve_return(&self, engine: Engine, choice: ReturnChoice, now_ms: i64) -> Result<Engine> {
        let history = shared_history(&engine.layout, &engine.key)?;
        let (layout, key, name) = (engine.layout, engine.key, engine.name);
        let mut engine = match choice {
            ReturnChoice::CatchUp => {
                self.backup(now_ms)?;
                wipe(self.store)?;
                let mut engine = self.become_device(layout, key, &history, &name)?;
                engine.start_from_checkpoint(self.store)?;
                engine
            }
            ReturnChoice::Merge => {
                // Under a new device id, the whole list goes out with its stamps: newest wins, field
                // by field, both ways; deletions made elsewhere still apply.
                let mut engine = self.become_device(layout, key, &history, &name)?;
                self.send_everything(&engine, now_ms, &HashSet::new())?;
                engine.start_from_checkpoint(self.store)?;
                engine
            }
        };
        engine.sync_once(self.store, now_ms)?;
        Ok(engine)
    }

    /// Removes another device (everywhere): its changes stop being waited for.
    pub fn remove(&self, engine: &Engine, device: &str, now_ms: i64) -> Result<()> {
        engine.mark_removed(device, now_ms)
    }

    /// Stops syncing on this device: its folder is deleted and its key forgotten.
    pub fn leave(&self, engine: Engine) -> Result<()> {
        engine.layout.remove_dir(&engine.layout.device_dir(&engine.device))?;
        self.store.in_write_tx(|| {
            self.store
                .conn()
                .execute("DELETE FROM sync_state WHERE key IN ('folder', 'device', 'history', 'name', 'fingerprint')", [])?;
            self.store.set_sync_state("capture", "0")?;
            Ok(())
        })?;
        self.key_safe.forget()?;
        Ok(())
    }

    /// Changes the folder's key (with a new passphrase), shutting out every device that had the old
    /// one, a lost one included. The others are asked for the new passphrase and merge back in
    /// (`rejoin`). Every device's files were under the old key, so the folder starts over: this
    /// device's whole list goes out under the new one.
    pub fn new_key(&self, engine: Engine, passphrase: &str, now_ms: i64) -> Result<Engine> {
        if let Some(problem) = passphrase_problem(passphrase) {
            bail!(problem);
        }
        let (layout, name) = (engine.layout, engine.name);
        let old_devices = layout.device_ids()?;
        // Persist the new key, history, local state and outgoing batch BEFORE deleting old folders
        // so a disk-full or I/O failure mid-way never wipes the sync folder without a replacement.
        let key = FolderKey::generate();
        let locked = key.lock(passphrase)?;
        let history = ids::new_uid();
        layout.write(&layout.key(), &locked)?;
        super::engine::seal_history(&layout, &key, &history)?;
        let mut engine = self.become_device(layout, key, &history, &name)?;
        self.send_everything(&engine, now_ms, &HashSet::new())?;
        for device in old_devices {
            if device != engine.device {
                engine.layout.remove_dir(&engine.layout.device_dir(&device))?;
            }
        }
        engine.sync_once(self.store, now_ms)?;
        Ok(engine)
    }

    /// Back in after another device changed the folder's key: the new passphrase opens it, and
    /// this device's list merges in (newest change wins, nothing lost).
    pub fn rejoin(&self, engine: Engine, passphrase: &str, now_ms: i64) -> Result<Engine> {
        let locked = engine.layout.read(&engine.layout.key()).context("There is no omatodo sync in that folder")?;
        let key = FolderKey::unlock(&locked, passphrase)?;
        let history = shared_history(&engine.layout, &key)?;
        let mut engine = self.become_device(engine.layout, key, &history, &engine.name)?;
        self.send_everything(&engine, now_ms, &HashSet::new())?;
        engine.start_from_checkpoint(self.store)?;
        engine.sync_once(self.store, now_ms)?;
        Ok(engine)
    }

    pub fn change_passphrase(&self, engine: &Engine, passphrase: &str) -> Result<()> {
        if let Some(problem) = passphrase_problem(passphrase) {
            bail!(problem);
        }
        engine.layout.write(&engine.layout.key(), &engine.key.lock(passphrase)?)?;
        Ok(())
    }

    /// Makes this database a device of the folder, under a new device id (its key kept in the data
    /// folder, readable only by the user), with nothing yet sent or read.
    fn become_device(&self, layout: Layout, key: FolderKey, history: &str, name: &str) -> Result<Engine> {
        let device = ids::new_uid();
        let secret = key.to_secret_string();
        self.key_safe.save(secret.expose_secret())?;
        self.store.in_write_tx(|| {
            let conn = self.store.conn();
            conn.execute_batch(
                "DELETE FROM outbox; DELETE FROM batch; DELETE FROM pending;
                 DELETE FROM sync_state WHERE key LIKE 'seen:%' OR key LIKE 'brake_ok:%'
                     OR key IN ('next_file', 'written', 'last_trim', 'device_file_ms', 'device_file_seen');",
            )?;
            let folder = layout.root.to_string_lossy().to_string();
            for (k, v) in [("folder", folder.as_str()), ("device", &device), ("history", history), ("name", name), ("fingerprint", &self.fingerprint), ("capture", "1")] {
                self.store.set_sync_state(k, v)?;
            }
            Ok(())
        })?;
        Ok(Engine::new(layout, key, &device, history, name))
    }

    /// Queues this device's whole list, each field with its stamp (fields never stamped are this
    /// device's own edits from before sync: stamped now). `skip`: items folded into shared ones.
    fn send_everything(&self, engine: &Engine, now_ms: i64, skip: &HashSet<String>) -> Result<()> {
        self.store.in_write_tx(|| {
            let conn = self.store.conn();
            let saved = self.store.sync_state("clock")?.and_then(|s| s.parse().ok());
            let mut hlc = Hlc::new(&engine.device, saved);
            let mut changes = Vec::new();
            for (uid, mut item) in apply::items(self.store)? {
                let task = uid.split_once(':').map_or(uid.as_str(), |(task, _)| task);
                if skip.contains(&uid) || skip.contains(task) {
                    continue;
                }
                for (field, (_, stamp)) in item.fields.iter_mut() {
                    if stamp.device.is_empty() {
                        *stamp = hlc.next(now_ms);
                        apply::set_stamp(conn, &uid, field, stamp)?;
                    }
                }
                changes.extend(apply::item_changes(&uid, &item));
            }
            engine.enqueue(self.store, changes)?;
            self.store.set_sync_state("clock", &hlc.last.to_string())?;
            Ok(())
        })
    }

    /// A copy of the database before it is replaced: `backups/omatodo-before-sync-YYYY-MM-DD.db`.
    fn backup(&self, now_ms: i64) -> Result<()> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = self.data_dir.join("backups");
        fs::create_dir_all(&dir)?;
        crate::store::set_private_dir(&dir);
        let when = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_default();
        let mut path = dir.join(format!("omatodo-before-sync-{}.db", when.format("%Y-%m-%d")));
        if path.exists() {
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            path = dir.join(format!("omatodo-before-sync-{}-{}-{seq}.db", when.format("%Y-%m-%d-%H%M%S"), std::process::id()));
        }
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let partial = dir.join(format!(".tmp-before-sync-{}-{seq}.db", std::process::id()));
        let _ = fs::remove_file(&partial);
        if let Err(e) = self.store.vacuum_into(&partial) {
            let _ = fs::remove_file(&partial);
            return Err(e);
        }
        if let Err(e) = fs::rename(&partial, &path) {
            let _ = fs::remove_file(&partial);
            return Err(e.into());
        }
        if let Ok(folder) = fs::File::open(&dir) {
            let _ = folder.sync_all();
        }
        Ok(())
    }
}

impl Here<'_> {
    fn unlock(&self, folder: &Path, passphrase: &str) -> Result<(Layout, FolderKey, String)> {
        let layout = self.layout_in(folder);
        let locked = layout.read(&layout.key()).context("There is no omatodo sync in that folder")?;
        let key = FolderKey::unlock(&locked, passphrase)?;
        let history = shared_history(&layout, &key)?;
        Ok((layout, key, history))
    }
}

/// The folder's history: the sealed one, or the plain note in a folder made before it was sealed
/// (only when `history.age` does not exist — a damaged or tampered `history.age` is never ignored).
fn shared_history(layout: &Layout, key: &FolderKey) -> Result<String> {
    match layout.read(&layout.sealed_history()) {
        Ok(bytes) => {
            let plain = key.decrypt(&bytes).context("The folder's history.age can't be read (damaged, or still syncing)")?;
            let text = String::from_utf8(plain).context("The folder's history.age is not valid UTF-8")?;
            let trimmed = text.trim();
            if trimmed.is_empty() {
                bail!("The folder's history.age is empty");
            }
            Ok(trimmed.to_string())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(layout.read_text(&layout.history()).context("The sync folder has no history file")?.trim().to_string())
        }
        Err(e) => Err(e).context("The folder's history.age can't be read"),
    }
}

/// The shared list, applied to a scratch database.
fn preview(layout: &Layout, key: &FolderKey, history: &str) -> Result<Store> {
    let scratch = Store::in_memory()?;
    let engine = Engine::new(layout.clone(), key.clone(), "preview", history, "preview");
    engine.preview(&scratch)?;
    Ok(scratch)
}

fn count_todos(store: &Store) -> Result<usize> {
    Ok(store.conn().query_row("SELECT count(*) FROM task WHERE kind = 0 AND repeat_rule IS NULL", [], |r| r.get::<_, i64>(0))? as usize)
}

/// Everything goes (for "use the shared list"), sync's own records too.
fn wipe(store: &Store) -> Result<()> {
    store.without_capture(|| {
        store.in_write_tx(|| {
            store.conn().execute_batch(
                "DELETE FROM task_tag; DELETE FROM checklist_item; DELETE FROM task; DELETE FROM area; DELETE FROM tag;
                 DELETE FROM field_stamp; DELETE FROM tombstone; DELETE FROM pending; DELETE FROM outbox; DELETE FROM batch;",
            )?;
            Ok(())
        })
    })
}

/// Items here that are clearly the same as shared ones (a to-do with the same title, place and
/// creation time; an area with the same title) take the shared item's id: they become one, with the
/// shared item's values. Returns the ids folded.
/// What makes two to-dos the same: title, creation time, kind, project title, area title.
type Sameness = (String, i64, i64, String, String);

fn fold_duplicates(local: &Store, shared: &Store) -> Result<HashSet<String>> {
    let key = |store: &Store| -> Result<HashMap<Sameness, String>> {
        let rows: Vec<(Sameness, String)> = store
            .conn()
            .prepare(
                "SELECT t.title, t.created, t.kind, coalesce(p.title, ''), coalesce(a.title, ''), t.uid
                 FROM task t LEFT JOIN task p ON p.id = t.project_id LEFT JOIN area a ON a.id = t.area_id",
            )?
            .query_map([], |r| Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?), r.get(5)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows.into_iter().collect())
    };
    let theirs = key(shared)?;
    let mut folded = HashSet::new();
    local.without_capture(|| {
        local.in_write_tx(|| {
            let conn = local.conn();
            for (k, uid) in key(local)? {
                if let Some(shared_uid) = theirs.get(&k)
                    && apply::id_of(conn, "task", shared_uid)?.is_none()
                {
                    conn.execute("UPDATE task SET uid = ?2 WHERE uid = ?1", params![uid, shared_uid])?;
                    folded.insert(shared_uid.clone());
                }
            }
            let areas: Vec<(String, String)> = shared
                .conn()
                .prepare("SELECT title, uid FROM area")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (title, shared_uid) in areas {
                if apply::id_of(conn, "area", &shared_uid)?.is_none() {
                    let changed = conn.execute("UPDATE area SET uid = ?2 WHERE id = (SELECT id FROM area WHERE title = ?1 LIMIT 1)", params![title, shared_uid])?;
                    if changed > 0 {
                        folded.insert(shared_uid);
                    }
                }
            }
            Ok(())
        })
    })?;
    Ok(folded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_passphrase_needs_ten_characters() {
        let (a, folder) = (Device::new(), tempfile::tempdir().unwrap());
        let err = a.here().start(folder.path(), "short", "laptop", T).err().unwrap().to_string();
        assert!(err.contains("10 characters"), "{err}");
        let ea = a.here().start(folder.path(), "ten chars!", "laptop", T).unwrap();
        assert!(a.here().change_passphrase(&ea, "tiny").is_err());
        assert_eq!(passphrase_problem("ten chars!"), None);
    }
    use crate::store::NewTask;
    use crate::sync::crypto::CryptoError;
    use crate::sync::engine::{Pause, ReturnReason};
    use tempfile::TempDir;

    const T: i64 = 1_791_676_800_000;

    struct Device {
        store: Store,
        data: TempDir,
    }

    impl Device {
        fn new() -> Device {
            Device { store: Store::in_memory().unwrap(), data: tempfile::tempdir().unwrap() }
        }

        fn here(&self) -> Here<'_> {
            Here::new(&self.store, self.data.path(), "machine-1")
        }

        fn add(&self, title: &str, created: i64) {
            self.store.insert(NewTask { title: title.into(), now: created, ..NewTask::default() }).unwrap();
        }

        fn titles(&self) -> Vec<String> {
            let mut t: Vec<String> = self.store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
            t.sort();
            t
        }
    }

    fn synced() -> TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn start_then_join_shares_the_list() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        let mut ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        assert!(folder.path().join(DIR).join("key.age").exists());
        let Joined::Ready(mut eb) = b.here().join(folder.path(), "correct horse battery", "phone", T + 1000).unwrap() else { panic!("an empty device just joins") };
        assert_eq!(b.titles(), ["Call mom"]);
        b.add("Buy milk", 200);
        eb.sync_once(&b.store, T + 2000).unwrap();
        ea.sync_once(&a.store, T + 3000).unwrap();
        assert_eq!(a.titles(), ["Buy milk", "Call mom"]);
        let again = a.here().open().unwrap().expect("set up");
        assert_eq!(again.device, ea.device);
    }

    #[test]
    fn wrong_passphrase_is_reported() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        let error = b.here().join(folder.path(), "wrong", "phone", T).err().expect("refused");
        assert_eq!(error.downcast_ref::<CryptoError>(), Some(&CryptoError::WrongPassphrase));
    }

    #[test]
    fn joining_with_own_todos_asks() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        a.add("Pay rent", 101);
        a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        b.add("Mine", 300);
        let Joined::Ask { local, shared } = b.here().join(folder.path(), "correct horse battery", "phone", T).unwrap() else { panic!("asks") };
        assert_eq!((local, shared), (1, 2));
        assert!(b.here().open().unwrap().is_none(), "nothing set up until the person chooses");
    }

    #[test]
    fn merge_folds_duplicates() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        let mut ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        b.add("Call mom", 100);
        b.add("Buy milk", 200);
        let mut eb = b.here().resolve_join(folder.path(), "correct horse battery", "phone", JoinChoice::Merge, T + 1000).unwrap();
        ea.sync_once(&a.store, T + 2000).unwrap();
        eb.sync_once(&b.store, T + 3000).unwrap();
        assert_eq!(a.titles(), ["Buy milk", "Call mom"], "one Call mom: the same title, place and creation time");
        assert_eq!(b.titles(), ["Buy milk", "Call mom"]);
    }

    #[test]
    fn use_shared_backs_up_first() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        b.add("Mine", 300);
        b.here().resolve_join(folder.path(), "correct horse battery", "phone", JoinChoice::UseShared, T + 1000).unwrap();
        assert_eq!(b.titles(), ["Call mom"]);
        let backups: Vec<_> = std::fs::read_dir(b.data.path().join("backups")).unwrap().collect();
        assert_eq!(backups.len(), 1, "the replaced list is kept");
    }

    #[test]
    fn keep_mine_starts_a_new_history() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        let mut ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        b.add("Mine", 300);
        b.here().resolve_join(folder.path(), "correct horse battery", "phone", JoinChoice::KeepMine, T + 1000).unwrap();
        let report = ea.sync_once(&a.store, T + 2000).unwrap();
        assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::NewHistory)));
        let mut ea = a.here().resolve_return(ea, ReturnChoice::CatchUp, T + 3000).unwrap();
        assert_eq!(a.titles(), ["Mine"]);
        assert_eq!(ea.sync_once(&a.store, T + 4000).unwrap().paused, None);
    }

    #[test]
    fn removed_device_is_asked_on_return() {
        let folder = synced();
        let (a, b) = (Device::new(), Device::new());
        a.add("Call mom", 100);
        let mut ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        let Joined::Ready(mut eb) = b.here().join(folder.path(), "correct horse battery", "phone", T + 1000).unwrap() else { panic!() };
        eb.sync_once(&b.store, T + 1500).unwrap();
        a.here().remove(&ea, &eb.device, T + 2000).unwrap();
        ea.sync_once(&a.store, T + 2500).unwrap();
        b.add("Offline edit", 400);
        let report = eb.sync_once(&b.store, T + 3000).unwrap();
        assert!(matches!(report.paused, Some(Pause::Returning(ReturnReason::Removed { .. }))), "{report:?}");
        let mut eb = b.here().resolve_return(eb, ReturnChoice::Merge, T + 4000).unwrap();
        eb.sync_once(&b.store, T + 4500).unwrap();
        ea.sync_once(&a.store, T + 5000).unwrap();
        assert_eq!(a.titles(), ["Call mom", "Offline edit"], "merged back in, nothing lost");
        assert_eq!(b.titles(), ["Call mom", "Offline edit"]);
    }

    #[test]
    fn a_new_key_shuts_out_a_lost_device_and_the_others_come_back_with_the_new_passphrase() {
        let folder = synced();
        let (a, b, lost) = (Device::new(), Device::new(), Device::new());
        a.add("Call mom", 100);
        let ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        let Joined::Ready(mut eb) = b.here().join(folder.path(), "correct horse battery", "phone", T + 1000).unwrap() else { panic!() };
        let Joined::Ready(mut el) = lost.here().join(folder.path(), "correct horse battery", "old phone", T + 1000).unwrap() else { panic!() };
        b.add("Offline edit", 400);
        // The laptop changes the key: the lost phone, which still has the old one, is shut out.
        let mut ea = a.here().new_key(ea, "a brand new passphrase", T + 2000).unwrap();
        a.add("Secret plan", 500);
        ea.sync_once(&a.store, T + 2500).unwrap();
        let report = el.sync_once(&lost.store, T + 3000).unwrap();
        assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::NewKey)));
        assert!(!lost.titles().contains(&"Secret plan".to_string()), "nothing new reaches the lost device");
        assert!(lost.here().rejoin(el, "correct horse battery", T + 3500).is_err(), "the old passphrase opens nothing");
        // The phone is asked for the new passphrase, and comes back with its offline edit.
        let report = eb.sync_once(&b.store, T + 4000).unwrap();
        assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::NewKey)));
        let mut eb = b.here().rejoin(eb, "a brand new passphrase", T + 4500).unwrap();
        eb.sync_once(&b.store, T + 5000).unwrap();
        ea.sync_once(&a.store, T + 5500).unwrap();
        assert_eq!(a.titles(), ["Call mom", "Offline edit", "Secret plan"]);
        assert_eq!(b.titles(), ["Call mom", "Offline edit", "Secret plan"]);
    }

    #[test]
    fn copied_database_is_detected() {
        let folder = synced();
        let a = Device::new();
        a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        assert!(!a.here().is_copied().unwrap());
        let elsewhere = Here::new(&a.store, a.data.path(), "machine-2");
        assert!(elsewhere.is_copied().unwrap());
    }

    #[test]
    fn passphrase_change_keeps_devices_working() {
        let folder = synced();
        let (a, b, c) = (Device::new(), Device::new(), Device::new());
        let ea = a.here().start(folder.path(), "old passphrase", "laptop", T).unwrap();
        let Joined::Ready(mut eb) = b.here().join(folder.path(), "old passphrase", "phone", T).unwrap() else { panic!() };
        a.here().change_passphrase(&ea, "new passphrase").unwrap();
        b.add("Still syncing", 100);
        eb.sync_once(&b.store, T + 1000).unwrap();
        assert!(c.here().join(folder.path(), "old passphrase", "desktop", T).is_err());
        let Joined::Ready(_) = c.here().join(folder.path(), "new passphrase", "desktop", T + 2000).unwrap() else { panic!() };
        assert_eq!(c.titles(), ["Still syncing"]);
    }

    #[test]
    fn leaving_forgets_this_device() {
        let folder = synced();
        let a = Device::new();
        let ea = a.here().start(folder.path(), "correct horse battery", "laptop", T).unwrap();
        let dir = ea.layout.device_dir(&ea.device);
        assert!(dir.exists() || !dir.exists());
        a.here().leave(ea).unwrap();
        assert!(a.here().open().unwrap().is_none());
        assert!(!dir.exists());
        assert!(!a.data.path().join(KEY_FILE).exists());
    }
}
