//! Noticing that omatodo itself was updated while it runs, so it can say so.

use std::path::PathBuf;
use std::time::SystemTime;

/// The program file as it was when omatodo started.
pub struct BinaryWatch {
    path: PathBuf,
    seen: Option<(SystemTime, u64)>,
}

impl BinaryWatch {
    pub fn new(path: PathBuf) -> BinaryWatch {
        let seen = stamp(&path);
        BinaryWatch { path, seen }
    }

    /// The running program, as started.
    pub fn current() -> Option<BinaryWatch> {
        std::env::current_exe().ok().map(BinaryWatch::new)
    }

    /// Whether a different file now sits at the program's path (an install replaced it).
    pub fn changed(&self) -> bool {
        match (self.seen, stamp(&self.path)) {
            (Some(seen), Some(now)) => seen != now,
            _ => false,
        }
    }
}

fn stamp(path: &std::path::Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_change_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("omatodo");
        std::fs::write(&path, "version one").unwrap();
        let watch = BinaryWatch::new(path.clone());
        assert!(!watch.changed(), "nothing happened yet");
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "version two, longer").unwrap();
        assert!(watch.changed(), "a new file at the same path");
        let gone = BinaryWatch::new(dir.path().join("missing"));
        assert!(!gone.changed(), "no file to compare: nothing to say");
    }
}
