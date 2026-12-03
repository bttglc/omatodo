//! Watches the active Omarchy theme and calls back (debounced) when it changes.
//! `omarchy-theme-set` stages the new theme and swaps the `current/theme` directory, so the
//! parent `current/` directory is watched recursively rather than the file itself.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_DEBOUNCE: Duration = Duration::from_secs(2);

/// Returns `None` when no Omarchy theme directory exists or the OS watcher cannot start.
/// Keep the returned watcher alive for as long as notifications are wanted.
pub fn spawn(on_change: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let dir = super::theme_dir_candidates().into_iter().find(|d| d.is_dir())?;
    spawn_at(&dir, on_change)
}

/// Watches the theme directory `dir` (through its parent, see above).
fn spawn_at(dir: &std::path::Path, on_change: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let watch_root = dir.parent()?.to_path_buf();

    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        // Only a change counts: Linux also reports reads (omatodo's own reload among them), and
        // reacting to those would reload again and again.
        if res.is_ok_and(|event| !matches!(event.kind, EventKind::Access(_))) {
            let _ = tx.send(());
        }
    })
    .ok()?;
    watcher.watch(&watch_root, RecursiveMode::Recursive).ok()?;

    thread::spawn(move || {
        while rx.recv().is_ok() {
            // Swallow the burst of events a theme switch produces, bounded by MAX_DEBOUNCE.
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// Linux reports reads too; omatodo reading the theme must not count as the theme changing,
    /// or every reload would set off the next one.
    #[test]
    fn reading_the_theme_is_not_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let theme = dir.path().join("current").join("theme");
        std::fs::create_dir_all(&theme).unwrap();
        let colors = theme.join("colors.toml");
        std::fs::write(&colors, "accent = \"#123456\"\n").unwrap();
        let (tx, rx) = mpsc::channel();
        let _watcher = spawn_at(&theme, move || {
            let _ = tx.send(());
        })
        .unwrap();
        thread::sleep(Duration::from_millis(300));
        for _ in 0..5 {
            std::fs::read_to_string(&colors).unwrap();
        }
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err(), "reads are not changes");
        std::fs::write(&colors, "accent = \"#654321\"\n").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "a write is");
    }
}
