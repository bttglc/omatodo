//! The sync folder on disk: where each file lives, and writing a file so that no reader ever sees
//! half of it (a temporary name, flushed, then renamed). Only the device a folder belongs to writes
//! in it. Layout: `docs/sync-format.md`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `<synced folder>/omagtd-sync`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Layout {
        Layout { root: root.into() }
    }

    pub fn key(&self) -> PathBuf {
        self.root.join("key.age")
    }

    pub fn history(&self) -> PathBuf {
        self.root.join("history")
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
        let mut numbers: Vec<u64> = names(&self.device_dir(device))?
            .iter()
            .filter_map(|name| name.strip_prefix("changes-")?.strip_suffix(".age")?.parse().ok())
            .collect();
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Every device with a folder here.
    pub fn device_ids(&self) -> io::Result<Vec<String>> {
        let mut ids: Vec<String> =
            names(&self.devices())?.into_iter().filter(|name| !name.starts_with('.') && self.device_dir(name).is_dir()).collect();
        ids.sort();
        Ok(ids)
    }

    /// `(remover, removed)` for every removal mark.
    pub fn removals(&self) -> io::Result<Vec<(String, String)>> {
        let mut marks = Vec::new();
        for by in self.device_ids()? {
            for removed in names(&self.removed_dir(&by))? {
                if !removed.starts_with('.') {
                    marks.push((by.clone(), removed));
                }
            }
        }
        Ok(marks)
    }
}

/// The names in a folder; none when it doesn't exist.
fn names(dir: &Path) -> io::Result<Vec<String>> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Writes `bytes` to `path` so that the file appears whole or not at all.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = dir.join(format!(".tmp-{name}-{}", std::process::id()));
    let mut file = fs::File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, path)?;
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
        let layout = Layout::new(dir.path().join("omagtd-sync"));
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
