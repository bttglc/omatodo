use std::process::Command;

fn omagtd(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omagtd")).args(args).output().unwrap()
}

#[test]
fn cli_version_prints() {
    let out = omagtd(&["--version"]);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "omagtd 0.1.0");
}

#[test]
fn cli_help_prints_usage() {
    let out = omagtd(&["--help"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--db"), "{text}");
    assert!(text.contains("OMAGTD_NOW"), "{text}");
}

#[test]
fn cli_bad_db_path_exits_1() {
    let out = omagtd(&["--db", "/nonexistent-dir/x/y.db"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!out.stderr.is_empty());
}

#[test]
fn cli_unknown_flag_exits_2() {
    let out = omagtd(&["--frobnicate"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--frobnicate"));
}

#[test]
fn cli_bad_clock_override_exits_1() {
    let out = Command::new(env!("CARGO_BIN_EXE_omagtd"))
        .args(["--db", "/nonexistent-dir/x/y.db"])
        .env("OMAGTD_NOW", "tomorrow")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("OMAGTD_NOW"));
}

#[test]
fn notify_without_due_reminders_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omagtd.db");
    let out = omagtd(&["--db", db.to_str().unwrap(), "notify"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stdout.is_empty());
}

#[test]
fn add_creates_inbox_task() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omagtd.db");
    let out = omagtd(&["--db", db.to_str().unwrap(), "add", "Buy", "milk"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Inbox"));
    let tasks = omagtd::store::Store::open(&db).unwrap().all_tasks().unwrap();
    assert_eq!(tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Buy milk"]);
    assert_eq!(tasks[0].start, omagtd::domain::task::Start::Inbox);
}

#[test]
fn add_with_date_schedules() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omagtd.db");
    let out = Command::new(env!("CARGO_BIN_EXE_omagtd"))
        .args(["--db", db.to_str().unwrap(), "add", "--notes", "two bags", "Pay", "rent", "tomorrow"])
        .env("OMAGTD_NOW", "2026-10-10T10:00")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let task = omagtd::store::Store::open(&db).unwrap().all_tasks().unwrap().pop().unwrap();
    assert_eq!((task.title.as_str(), task.notes.as_str()), ("Pay rent", "two bags"));
    assert_eq!(task.start_date, omagtd::domain::day::from_text("2026-10-11"));
}

#[test]
fn add_without_title_exits_2() {
    let out = omagtd(&["add"]);
    assert_eq!(out.status.code(), Some(2));
}
