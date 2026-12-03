//! Rolling daily backups: `VACUUM INTO <database folder>/backups/omatodo-YYYY-MM-DD.db`, keeping
//! the newest seven. To restore, copy a backup over the database while omatodo is closed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;

use crate::domain::day::Day;
use crate::store::Store;

/// How many daily backups are kept.
pub const KEEP: usize = 7;

/// Writes today's backup unless there already is one; returns its path when one was written.
pub fn backup_if_due(store: &Store, db_path: &Path, today: Day) -> Result<Option<PathBuf>> {
    let dir = db_path.parent().unwrap_or(Path::new(".")).join("backups");
    let target = dir.join(format!("omatodo-{}.db", crate::domain::day::to_text(today)));
    if target.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(&dir)?;
    crate::store::set_private_dir(&dir);
    // Written under a unique temporary name, then renamed: a copy cut off (a full disk) is never
    // taken for today's backup, and two processes starting at the same moment never collide.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let partial = dir.join(format!(
        ".tmp-omatodo-{}-{}-{}.db",
        crate::domain::day::to_text(today),
        std::process::id(),
        seq
    ));
    let _ = std::fs::remove_file(&partial);
    if let Err(e) = store.vacuum_into(&partial) {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&partial, &target) {
        let _ = std::fs::remove_file(&partial);
        return Err(e.into());
    }
    if let Ok(d) = std::fs::File::open(&dir) {
        let _ = d.sync_all();
    }
    // Keep the newest few daily ones (`omatodo-YYYY-MM-DD.db`; names sort by date). Others, such as
    // the copy made before joining sync, are left alone.
    let daily = |name: &str| name.strip_prefix("omatodo-").and_then(|n| n.strip_suffix(".db")).is_some_and(|d| crate::domain::day::from_text(d).is_some());
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(daily))
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(KEEP);
    for old in &backups[..excess] {
        match std::fs::remove_file(old) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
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
        let db = dir.path().join("omatodo.db");
        let store = Store::open(&db).unwrap();
        store.insert(NewTask { title: "Keep me".into(), now: 1, ..NewTask::default() }).unwrap();
        let first = backup_if_due(&store, &db, day("2026-10-10")).unwrap().expect("first backup");
        assert_eq!(first, dir.path().join("backups/omatodo-2026-10-10.db"));
        let copy = Store::open(&first).unwrap().all_tasks().unwrap();
        assert_eq!(copy.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Keep me"]);
        assert_eq!(backup_if_due(&store, &db, day("2026-10-10")).unwrap(), None, "once a day");
        assert!(backup_if_due(&store, &db, day("2026-10-11")).unwrap().is_some());
    }

    #[test]
    fn keeps_the_newest_seven() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("omatodo.db");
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
        assert_eq!(names.first().map(String::as_str), Some("omatodo-2026-10-03.db"));
        assert_eq!(names.last().map(String::as_str), Some("omatodo-2026-10-09.db"));
    }

    #[test]
    fn backups_made_before_joining_sync_are_left_alone_and_never_crowd_out_today() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("omatodo.db");
        let store = Store::open(&db).unwrap();
        std::fs::create_dir_all(dir.path().join("backups")).unwrap();
        for d in 1..=8 {
            std::fs::write(dir.path().join(format!("backups/omatodo-before-sync-2026-09-{d:02}.db")), b"kept").unwrap();
        }
        let today = backup_if_due(&store, &db, day("2026-10-10")).unwrap().expect("today's backup");
        assert!(today.exists(), "today's backup stays");
        assert!(dir.path().join("backups/omatodo-before-sync-2026-09-01.db").exists());
        let leftovers = std::fs::read_dir(dir.path().join("backups")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".tmp")).count();
        assert_eq!(leftovers, 0);
    }
}
