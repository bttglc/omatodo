//! Watching the sync folder, so the window applies other devices' changes as soon as the sync tool
//! delivers them (and doesn't have to wait for the minute check).

use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// A sync tool writes a file in steps: wait for the burst to end, then call back once.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// Cap debounce waiting so continuous file churn cannot starve callbacks indefinitely.
const MAX_DEBOUNCE: Duration = Duration::from_secs(2);

/// Calls `on_change` when anything in `root` changes. `None` when the folder can't be watched (the
/// minute check still syncs). Keep the watcher alive for as long as changes are wanted.
pub fn spawn(root: &Path, on_change: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        // Only changes count: reads (omatodo's own among them) would wake it again and again.
        if res.is_ok_and(|event| !matches!(event.kind, EventKind::Access(_))) {
            let _ = tx.send(());
        }
    })
    .ok()?;
    watcher.watch(root, RecursiveMode::Recursive).ok()?;
    thread::spawn(move || {
        while rx.recv().is_ok() {
            let deadline = Instant::now() + MAX_DEBOUNCE;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                if rx.recv_timeout(DEBOUNCE.min(remaining)).is_err() {
                    break;
                }
            }
            on_change();
        }
    });
    Some(watcher)
}
