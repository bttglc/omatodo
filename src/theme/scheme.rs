//! The system's light or dark preference (`color-scheme`), read and watched through `gsettings`.
//! Omarchy writes it when its theme changes; other tools (a schedule, a toggle) may too. No
//! preference, no `gsettings` or an error read as dark, as omatodo and Omarchy are dark first.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

const SCHEMA: &str = "org.gnome.desktop.interface";
const KEY: &str = "color-scheme";

/// Whether `gsettings` said light: `'prefer-light'`, also inside a `monitor` line.
pub fn parse(text: &str) -> bool {
    text.contains("prefer-light")
}

/// Whether the system prefers light now.
pub fn prefers_light() -> bool {
    prefers_light_with("gsettings")
}

pub fn prefers_light_with(program: &str) -> bool {
    Command::new(program)
        .args(["get", SCHEMA, KEY])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())
        .is_some_and(|out| parse(&String::from_utf8_lossy(&out.stdout)))
}

/// `gsettings monitor` running for as long as this is kept; it stops with it.
pub struct Watch(Child);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Calls `on_change` with the new preference (true: light) each time it changes. `None` when
/// `gsettings` can't start.
pub fn watch(on_change: impl Fn(bool) + Send + 'static) -> Option<Watch> {
    watch_with("gsettings", on_change)
}

pub fn watch_with(program: &str, on_change: impl Fn(bool) + Send + 'static) -> Option<Watch> {
    let mut child = Command::new(program)
        .args(["monitor", SCHEMA, KEY])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            on_change(parse(&line));
        }
    });
    Some(Watch(child))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_each_answer() {
        assert!(parse("'prefer-light'\n"));
        assert!(parse("color-scheme: 'prefer-light'"), "a line from gsettings monitor");
        assert!(!parse("'prefer-dark'\n"));
        assert!(!parse("'default'\n"), "no preference: dark, as omatodo and Omarchy are");
        assert!(!parse(""));
    }

    #[test]
    fn no_gsettings_means_dark() {
        assert!(!prefers_light_with("/nonexistent/gsettings"));
        assert!(watch_with("/nonexistent/gsettings", |_| {}).is_none(), "nothing spawned");
    }
}
