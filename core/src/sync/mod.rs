//! Sync: one list on every device through a folder the user already syncs. Each device writes its
//! own encrypted change files; every device applies everyone's changes field by field (newer stamp
//! wins), so the same changes give the same list in any order. No terminal code lives here. The
//! folder's format: `docs/sync-format.md`.

pub mod apply;
pub mod capture;
pub mod clock;
pub mod crypto;
pub mod engine;
pub mod folder;
pub mod format;
pub mod ids;
pub mod merge3;
pub mod setup;
pub mod storage;
#[cfg(test)]
mod sim_tests;

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::store::Store;
use engine::{Engine, Pause, Report};
use setup::Here;

/// Where this device keeps its sync key: next to the database.
pub fn data_dir_of(db_path: &Path) -> PathBuf {
    db_path.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// The computer's name, the default name of this device in the device list.
pub fn device_name() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().split('.').next().unwrap_or_default().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "this device".to_string())
}

/// This machine and this database path, as a short id: a database copied to another machine (or
/// another path) has another, so two devices never sync as one.
pub fn fingerprint(db_path: &Path) -> String {
    let machine = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .iter()
        .find_map(|f| std::fs::read_to_string(f).ok())
        .or_else(|| {
            let out = std::process::Command::new("hostname").output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).to_string())
        })
        .unwrap_or_default();
    let path = db_path.canonicalize().unwrap_or_else(|_| db_path.to_path_buf());
    ids::hashed(&format!("{}|{}", machine.trim(), path.display()))
}

/// The engine this database syncs with, if sync is set up and the database wasn't copied (then
/// the reason, to show).
pub fn open(store: &Store, db_path: &Path) -> Result<Result<Option<Engine>, Pause>> {
    let fingerprint = fingerprint(db_path);
    let here = Here::new(store, &data_dir_of(db_path), &fingerprint);
    if here.is_copied()? {
        return Ok(Err(Pause::CopiedDatabase));
    }
    Ok(Ok(here.open()?))
}

/// One sync round for a short-lived command (`omatodo add`, quick entry, the timer, `omatodo sync`):
/// `None` when sync isn't set up. `theme`: the colors this computer shows, put in the folder for
/// the phone when they changed.
pub fn run_once(store: &Store, db_path: &Path, now_ms: i64, theme: Option<&format::ThemeFile>) -> Result<Option<Report>> {
    match open(store, db_path)? {
        Err(pause) => Ok(Some(Report { paused: Some(pause), ..Report::default() })),
        Ok(None) => Ok(None),
        Ok(Some(mut engine)) => {
            if let Some(theme) = theme {
                engine.publish_theme(store, theme)?;
            }
            Ok(Some(engine.sync_once(store, now_ms)?))
        }
    }
}
