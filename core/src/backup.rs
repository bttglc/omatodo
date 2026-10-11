//! Rolling daily backups: `VACUUM INTO <database folder>/backups/omagtd-YYYY-MM-DD.db`, keeping
//! the newest seven. To restore, copy a backup over the database while omagtd is closed.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::domain::day::Day;
use crate::store::Store;

/// How many daily backups are kept.
pub const KEEP: usize = 7;

/// Writes today's backup unless there already is one; returns its path when one was written.
pub fn backup_if_due(store: &Store, db_path: &Path, today: Day) -> Result<Option<PathBuf>> {
    let dir = db_path.parent().unwrap_or(Path::new(".")).join("backups");
    let target = dir.join(format!("omagtd-{}.db", crate::domain::day::to_text(today)));
    if target.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(&dir)?;
    store.vacuum_into(&target)?;
    // Keep the newest few; names sort by date.
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("omagtd-") && n.ends_with(".db"))
        })
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(KEEP);
    for old in &backups[..excess] {
        std::fs::remove_file(old)?;
    }
    Ok(Some(target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewTask;

    fn day(text: &str) -> Day {
        crate::domain::day::from_text(text).unwrap()
    }

    #[test]
    fn backs_up_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("omagtd.db");
        let store = Store::open(&db).unwrap();
        store.insert(NewTask { title: "Keep me".into(), now: 1, ..NewTask::default() }).unwrap();
        let first = backup_if_due(&store, &db, day("2026-10-10")).unwrap().expect("first backup");
        assert_eq!(first, dir.path().join("backups/omagtd-2026-10-10.db"));
        let copy = Store::open(&first).unwrap().all_tasks().unwrap();
        assert_eq!(copy.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Keep me"]);
        assert_eq!(backup_if_due(&store, &db, day("2026-10-10")).unwrap(), None, "once a day");
        assert!(backup_if_due(&store, &db, day("2026-10-11")).unwrap().is_some());
    }

    #[test]
    fn keeps_the_newest_seven() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("omagtd.db");
        let store = Store::open(&db).unwrap();
        for d in 1..=9 {
            backup_if_due(&store, &db, day(&format!("2026-10-{d:02}"))).unwrap();
        }
        let mut names: Vec<String> = std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), KEEP);
        assert_eq!(names.first().map(String::as_str), Some("omagtd-2026-10-03.db"));
        assert_eq!(names.last().map(String::as_str), Some("omagtd-2026-10-09.db"));
    }
}
