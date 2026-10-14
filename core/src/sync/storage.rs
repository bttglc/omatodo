//! Where sync keeps things. The folder's files go through `Storage`: plain files on a computer; on
//! a phone, the folder the person picked, through the phone's document API. This device's folder
//! key goes through `KeySafe`: a private file on a computer; on a phone, the system's key store.
//! Paths are as `Layout` builds them (absolute on a computer, relative to the picked folder on a
//! phone).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::folder::write_atomic;

/// One name in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// When it was last written (Unix ms), where the storage knows.
    pub modified_ms: Option<i64>,
}

/// The sync folder's files.
pub trait Storage: Send + Sync {
    /// The entries of a folder; none when it doesn't exist.
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>>;
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Writes a whole file, making its folders: a reader sees the old file, the new one, or (where
    /// the storage can't replace in one step) briefly none, never a part of one.
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn make_dir(&self, dir: &Path) -> io::Result<()>;
    /// Removes a file; a missing one is fine.
    fn remove(&self, path: &Path) -> io::Result<()>;
    /// Removes a folder and everything in it; a missing one is fine.
    fn remove_dir(&self, dir: &Path) -> io::Result<()>;
    fn is_dir(&self, path: &Path) -> bool;
}

/// Plain files (a computer).
#[derive(Debug, Clone, Copy, Default)]
pub struct FsStorage;

fn missing_ok(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl Storage for FsStorage {
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        match fs::read_dir(dir) {
            Ok(entries) => Ok(entries
                .filter_map(|e| {
                    let e = e.ok()?;
                    let modified_ms = e
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64);
                    Some(Entry { name: e.file_name().into_string().ok()?, is_dir: e.file_type().ok()?.is_dir(), modified_ms })
                })
                .collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        write_atomic(path, bytes)
    }

    fn make_dir(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        missing_ok(fs::remove_file(path))
    }

    fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        missing_ok(fs::remove_dir_all(dir))
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }
}

/// Files in memory, for tests: a write can be made to fail.
#[derive(Debug, Default)]
pub struct MemStorage {
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    dirs: Mutex<std::collections::BTreeSet<PathBuf>>,
    writes_left: Mutex<Option<usize>>,
}

impl MemStorage {
    /// Lets `n` more writes succeed, then fails every write.
    pub fn fail_write_after(&self, n: usize) {
        *self.writes_left.lock().unwrap() = Some(n);
    }

    fn add_dirs(&self, path: &Path) {
        let mut dirs = self.dirs.lock().unwrap();
        for ancestor in path.ancestors().skip(1) {
            if !ancestor.as_os_str().is_empty() {
                dirs.insert(ancestor.to_path_buf());
            }
        }
    }
}

impl Storage for MemStorage {
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let child = |p: &Path| p.parent() == Some(dir);
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut entries: Vec<Entry> =
            self.dirs.lock().unwrap().iter().filter(|d| child(d)).map(|d| Entry { name: name(d), is_dir: true, modified_ms: None }).collect();
        entries.extend(self.files.lock().unwrap().keys().filter(|f| child(f)).map(|f| Entry { name: name(f), is_dir: false, modified_ms: None }));
        Ok(entries)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if let Some(left) = self.writes_left.lock().unwrap().as_mut() {
            if *left == 0 {
                return Err(io::Error::other("write failed (test)"));
            }
            *left -= 1;
        }
        self.add_dirs(path);
        self.files.lock().unwrap().insert(path.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn make_dir(&self, dir: &Path) -> io::Result<()> {
        self.add_dirs(&dir.join("x"));
        Ok(())
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.files.lock().unwrap().remove(path);
        Ok(())
    }

    fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        self.files.lock().unwrap().retain(|p, _| !p.starts_with(dir));
        self.dirs.lock().unwrap().retain(|p| !p.starts_with(dir));
        Ok(())
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.lock().unwrap().contains(path)
    }
}

/// This device's folder key, kept out of the sync folder.
pub trait KeySafe: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, secret: &str) -> anyhow::Result<()>;
    /// Forgets the key; nothing to forget is fine.
    fn forget(&self) -> anyhow::Result<()>;
}

/// A private file next to the database (a computer): readable by its owner only.
#[derive(Debug, Clone)]
pub struct FileKeySafe {
    pub path: PathBuf,
}

impl KeySafe for FileKeySafe {
    fn load(&self) -> Option<String> {
        fs::read_to_string(&self.path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Written private from the first byte (never readable by others, even for a moment).
    fn save(&self, secret: &str) -> anyhow::Result<()> {
        use std::io::Write;
        let dir = self.path.parent().ok_or_else(|| anyhow::anyhow!("no folder for the key"))?;
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!(".tmp-key-{}", std::process::id()));
        missing_ok(fs::remove_file(&temp))?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(secret.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, &self.path)?;
        Ok(())
    }

    fn forget(&self) -> anyhow::Result<()> {
        Ok(missing_ok(fs::remove_file(&self.path))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::folder::Layout;
    use std::sync::Arc;

    #[test]
    fn fs_storage_writes_whole_and_lists_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let fs = FsStorage;
        let file = dir.path().join("a/b/file.age");
        fs.write(&file, b"first").unwrap();
        fs.write(&file, b"second").unwrap();
        assert_eq!(fs.read(&file).unwrap(), b"second");
        fs.make_dir(&dir.path().join("a/sub")).unwrap();
        let mut entries = fs.list(&dir.path().join("a")).unwrap();
        entries.sort_by(|x, y| x.name.cmp(&y.name));
        let names = |entries: Vec<Entry>| entries.into_iter().map(|e| (e.name, e.is_dir)).collect::<Vec<_>>();
        assert_eq!(names(entries), [("b".to_string(), true), ("sub".to_string(), true)]);
        assert_eq!(names(fs.list(&dir.path().join("a/b")).unwrap()), [("file.age".to_string(), false)], "no temporary names left");
        assert!(fs.list(&dir.path().join("missing")).unwrap().is_empty());
        fs.remove(&dir.path().join("missing.age")).unwrap();
        fs.remove_dir(&dir.path().join("a")).unwrap();
        fs.remove_dir(&dir.path().join("a")).unwrap();
        assert!(!fs.is_dir(&dir.path().join("a")));
    }

    #[test]
    fn mem_storage_fails_the_nth_write() {
        let mem = MemStorage::default();
        let path = Path::new("omatodo-sync/devices/A/device.age");
        mem.write(path, b"old").unwrap();
        mem.fail_write_after(1);
        mem.write(path, b"next").unwrap();
        assert!(mem.write(path, b"broken").is_err());
        assert_eq!(mem.read(path).unwrap(), b"next", "a failed write leaves the last whole file");
        assert!(mem.is_dir(Path::new("omatodo-sync/devices")));
    }

    #[test]
    fn a_layout_reads_through_its_storage() {
        let mem = Arc::new(MemStorage::default());
        let layout = Layout::with_storage("omatodo-sync", mem.clone());
        for n in [2, 1] {
            layout.write(&layout.change_file("A", n), b"x").unwrap();
        }
        mem.write(&layout.devices().join("stray.txt"), b"not a device").unwrap();
        assert_eq!(layout.change_numbers("A").unwrap(), [1, 2]);
        assert_eq!(layout.device_ids().unwrap(), ["A"], "a file in devices/ is no device");
        assert!(layout.is_dir(&layout.root));
    }

    #[test]
    fn the_key_file_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let safe = FileKeySafe { path: dir.path().join("data/sync.key") };
        assert_eq!(safe.load(), None);
        safe.save("AGE-SECRET-KEY-1TEST").unwrap();
        assert_eq!(safe.load().as_deref(), Some("AGE-SECRET-KEY-1TEST"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&safe.path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        safe.forget().unwrap();
        safe.forget().unwrap();
        assert_eq!(safe.load(), None);
    }
}
