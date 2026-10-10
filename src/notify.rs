//! Desktop notifications: `notify-send` (any freedesktop notification daemon: Omarchy's shell, mako…)
//! or, on macOS, `osascript`.

use std::process::{Command, Stdio};

/// Shows a notification; returns whether a notifier ran successfully.
pub fn send(title: &str, body: &str) -> bool {
    let quiet = |mut command: Command| {
        command.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    let mut notify_send = Command::new("notify-send");
    notify_send.args(["--app-name=omagtd", "--icon=omagtd", title, body]);
    if quiet(notify_send) {
        return true;
    }
    if cfg!(target_os = "macos") {
        let script = format!("display notification {:?} with title {:?}", body, title);
        let mut osascript = Command::new("osascript");
        osascript.args(["-e", &script]);
        return quiet(osascript);
    }
    false
}
