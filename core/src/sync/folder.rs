//! The sync folder on disk: where each file lives, and writing a file so that no reader ever sees
//! half of it (a temporary name, flushed, then renamed). Only the device a folder belongs to writes
//! in it. Layout: `docs/sync-format.md`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use super::storage::{FsStorage, Storage};

/// Whether `id` is safe to use as a single filename component in the sync folder (no separators,
/// traversal, control characters, or leading dots).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('.')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `<synced folder>/omatodo-sync`, and the storage its files are reached through.
#[derive(Clone)]
pub struct Layout {
    pub root: PathBuf,
    pub storage: Arc<dyn Storage>,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout").field("root", &self.root).finish()
    }
}

impl PartialEq for Layout {
    fn eq(&self, other: &Layout) -> bool {
        self.root == other.root
    }
}

impl Eq for Layout {}

impl Layout {
    /// A folder of plain files (a computer).
    pub fn new(root: impl Into<PathBuf>) -> Layout {
        Layout::with_storage(root, Arc::new(FsStorage))
    }

    /// A folder reached through `storage` (a phone: `root` is relative to the picked folder).
    pub fn with_storage(root: impl Into<PathBuf>, storage: Arc<dyn Storage>) -> Layout {
        Layout { root: root.into(), storage }
    }

    pub fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.storage.read(path)
    }

    pub fn read_text(&self, path: &Path) -> io::Result<String> {
        String::from_utf8(self.read(path)?).map_err(io::Error::other)
    }

    /// Writes a whole file (see `Storage::write`).
    pub fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.storage.write(path, bytes)
    }

    pub fn make_dir(&self, dir: &Path) -> io::Result<()> {
        self.storage.make_dir(dir)
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        self.storage.remove(path)
    }

    pub fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        self.storage.remove_dir(dir)
    }

    pub fn is_dir(&self, path: &Path) -> bool {
        self.storage.is_dir(path)
    }

    pub fn exists(&self, path: &Path) -> bool {
        self.storage.exists(path)
    }

    pub fn key(&self) -> PathBuf {
        self.root.join("key.age")
    }

    pub fn history(&self) -> PathBuf {
        self.root.join("history")
    }

    /// The history's id sealed with the folder's key (the plain `history` is only a note).
    pub fn sealed_history(&self) -> PathBuf {
        self.root.join("history.age")
    }

    pub fn readme(&self) -> PathBuf {
        self.root.join("README.txt")
    }

    pub fn devices(&self) -> PathBuf {
        self.root.join("devices")
    }

    pub fn device_dir(&self, device: &str) -> PathBuf {
        self.devices().join(device)
    }

    pub fn device_file(&self, device: &str) -> PathBuf {
        self.device_dir(device).join("device.age")
    }

    /// The colors a computer shows (for the phone).
    pub fn theme_file(&self, device: &str) -> PathBuf {
        self.device_dir(device).join("theme.age")
    }

    pub fn checkpoint(&self, device: &str) -> PathBuf {
        self.device_dir(device).join("checkpoint.age")
    }

    pub fn change_file(&self, device: &str, number: u64) -> PathBuf {
        self.device_dir(device).join(format!("changes-{number:06}.age"))
    }

    pub fn removed_dir(&self, device: &str) -> PathBuf {
        self.device_dir(device).join("removed")
    }

    /// The numbers of a device's change files, smallest first.
    pub fn change_numbers(&self, device: &str) -> io::Result<Vec<u64>> {
        let mut numbers: Vec<u64> = self
            .storage
            .list(&self.device_dir(device))?
            .iter()
            .filter(|e| !e.is_dir)
            .filter_map(|e| e.name.strip_prefix("changes-")?.strip_suffix(".age")?.parse().ok())
            .collect();
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Every device with a folder here.
    pub fn device_ids(&self) -> io::Result<Vec<String>> {
        let mut ids: Vec<String> = self
            .storage
            .list(&self.devices())?
            .into_iter()
            .filter(|e| e.is_dir && valid_id(&e.name))
            .map(|e| e.name)
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// `(remover, removed)` for every removal mark.
    pub fn removals(&self) -> io::Result<Vec<(String, String)>> {
        let mut marks = Vec::new();
        for by in self.device_ids()? {
            for removed in self.storage.list(&self.removed_dir(&by))? {
                if !removed.is_dir
                    && !removed.name.starts_with('.')
                    && !removed.name.contains(['/', '\\', '\0'])
                    && removed.name != ".."
                {
                    marks.push((by.clone(), removed.name));
                }
            }
        }
        Ok(marks)
    }
}

/// How old a temporary file must be before it counts as a write that was cut off.
const CUT_OFF_AFTER_MS: i64 = 60 * 60 * 1000;

impl Layout {
    /// Removes this device's temporary files left by writes cut off long ago (a crash between
    /// writing and renaming). Recent ones may be another process's write in progress; files of
    /// unknown age and other devices' files are left alone. Returns how many went.
    pub fn clear_cut_off_writes(&self, device: &str) -> io::Result<usize> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let dir = self.device_dir(device);
        let mut cleared = 0;
        for entry in self.storage.list(&dir)? {
            if !entry.is_dir
                && entry.name.starts_with(".tmp-")
                && !entry.name.contains(['/', '\\', '\0'])
                && entry.modified_ms.is_some_and(|m| m <= now && now.saturating_sub(m) > CUT_OFF_AFTER_MS)
            {
                self.storage.remove(&dir.join(&entry.name))?;
                cleared += 1;
            }
        }
        Ok(cleared)
    }
}

/// Writes `bytes` to `path` so that the file appears whole or not at all.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".tmp-{name}-{}-{seq}", std::process::id()));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let write_res = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    // The rename itself survives a crash once the folder is flushed (not possible everywhere).
    if let Ok(folder) = fs::File::open(dir) {
        let _ = folder.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_found_by_number() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path().join("omatodo-sync"));
        for n in [3, 1, 12] {
            write_atomic(&layout.change_file("Abc", n), b"x").unwrap();
        }
        write_atomic(&layout.device_dir("Abc").join(".tmp-changes-000013.age"), b"half").unwrap();
        write_atomic(&layout.device_file("Abc"), b"d").unwrap();
        assert_eq!(layout.change_numbers("Abc").unwrap(), [1, 3, 12], "only finished change files");
        assert_eq!(layout.change_numbers("Nobody").unwrap(), Vec::<u64>::new());
        write_atomic(&layout.removed_dir("Abc").join("Xyz"), b"").unwrap();
        assert_eq!(layout.device_ids().unwrap(), ["Abc"]);
        assert_eq!(layout.removals().unwrap(), [("Abc".to_string(), "Xyz".to_string())]);
    }

    #[test]
    fn writing_replaces_whole_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/file.age");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(leftovers.len(), 1, "no temporary files left: {leftovers:?}");
    }
}
