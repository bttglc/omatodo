//! Watches the active Omarchy theme and calls back (debounced) when it changes.
//! `omarchy-theme-set` stages the new theme and swaps the `current/theme` directory, so the
//! parent `current/` directory is watched recursively rather than the file itself.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE: Duration = Duration::from_millis(150);

/// Returns `None` when no Omarchy theme directory exists or the OS watcher cannot start.
/// Keep the returned watcher alive for as long as notifications are wanted.
pub fn spawn(on_change: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let dir = super::theme_dir_candidates().into_iter().find(|d| d.is_dir())?;
    let watch_root = dir.parent()?.to_path_buf();

    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if res.is_ok() {
            let _ = tx.send(());
        }
    })
    .ok()?;
    watcher.watch(&watch_root, RecursiveMode::Recursive).ok()?;

    thread::spawn(move || {
        while rx.recv().is_ok() {
            // Swallow the burst of events a theme switch produces, then notify once.
            while rx.recv_timeout(DEBOUNCE).is_ok() {}
            on_change();
        }
    });
    Some(watcher)
}
