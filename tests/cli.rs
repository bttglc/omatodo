use std::process::Command;

fn omatodo(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omatodo")).args(args).output().unwrap()
}

fn omatodo_env(args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omatodo")).args(args).envs(env.iter().copied()).output().unwrap()
}

#[test]
fn cli_version_prints() {
    let out = omatodo(&["--version"]);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "omatodo 0.1.0");
}

#[test]
fn cli_help_prints_usage() {
    let out = omatodo(&["--help"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--db"), "{text}");
    assert!(text.contains("OMATODO_NOW"), "{text}");
}

#[test]
fn cli_bad_db_path_exits_1() {
    let out = omatodo(&["--db", "/nonexistent-dir/x/y.db"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!out.stderr.is_empty());
}

#[test]
fn cli_unknown_flag_exits_2() {
    let out = omatodo(&["--frobnicate"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--frobnicate"));
}

#[test]
fn cli_bad_clock_override_exits_1() {
    let out = Command::new(env!("CARGO_BIN_EXE_omatodo"))
        .args(["--db", "/nonexistent-dir/x/y.db"])
        .env("OMATODO_NOW", "tomorrow")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("OMATODO_NOW"));
}

#[test]
fn notify_without_due_reminders_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let out = omatodo(&["--db", db.to_str().unwrap(), "notify"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stdout.is_empty());
}

#[test]
fn notify_creates_the_days_repeating_todos() {
    // The timer runs even when the app is closed; a repeating to-do's reminder needs its instance.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    {
        let store = omatodo::store::Store::open(&db).unwrap();
        let task = omatodo::store::NewTask { title: "Water plants".into(), now: 1, ..Default::default() };
        let id = store.insert(task).unwrap();
        let place = omatodo::domain::when::placement(omatodo::domain::when::When::Today, today);
        store.apply_placement(id, &place, 1).unwrap();
        let rule = omatodo::domain::repeat::parse_rule("daily").unwrap().unwrap();
        store.set_repeat(id, Some(&rule), today, 2).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_omatodo"))
        .args(["--db", db.to_str().unwrap(), "notify"])
        .env("OMATODO_NOW", "2026-10-11T08:00")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let tasks = omatodo::store::Store::open(&db).unwrap().all_tasks().unwrap();
    let tomorrow = today.succ_opt();
    assert!(
        tasks.iter().any(|t| !t.is_template() && t.title == "Water plants" && t.start_date == tomorrow),
        "{tasks:?}"
    );
}

#[test]
fn without_a_terminal_it_explains_instead_of_crashing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let db = db.to_str().unwrap();
    for args in [vec!["--db", db], vec!["--db", db, "quick"]] {
        let out = omatodo(&args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("needs a terminal"), "{err}");
    }
}

#[test]
fn add_reads_the_date_format_setting() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    std::fs::create_dir_all(dir.path().join("omatodo")).unwrap();
    std::fs::write(dir.path().join("omatodo/config.toml"), "date_format = \"DD-MM-YYYY\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_omatodo"))
        .args(["--db", db.to_str().unwrap(), "add", "Pay", "rent", "20-10-2026"])
        .env("XDG_CONFIG_HOME", dir.path())
        .env("OMATODO_NOW", "2026-10-10T10:00")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Tue, Oct 20"), "{}", String::from_utf8_lossy(&out.stdout));
    let tasks = omatodo::store::Store::open(&db).unwrap().all_tasks().unwrap();
    assert_eq!(tasks[0].title, "Pay rent");
    assert_eq!(tasks[0].start_date, chrono::NaiveDate::from_ymd_opt(2026, 10, 20));
}

#[test]
fn add_with_markers_and_flags() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    {
        let store = omatodo::store::Store::open(&db).unwrap();
        let area = store.insert_area("Home improvement").unwrap();
        let task = omatodo::store::NewTask {
            title: "Kitchen".into(),
            kind: omatodo::domain::task::Kind::Project,
            start: omatodo::domain::task::Start::Anytime,
            area: Some(area),
            now: 1,
            ..Default::default()
        };
        store.insert(task).unwrap();
    }
    let run = |args: &[&str]| omatodo(&[&["--db", db.to_str().unwrap(), "add"], args].concat());
    let out = run(&["Buy", "paint", "+kit"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Kitchen"), "{}", String::from_utf8_lossy(&out.stdout));
    let out = run(&["--area", "Home improvement", "Sand", "floors"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = run(&["--project", "Nope", "Lost"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no project"), "{}", String::from_utf8_lossy(&out.stderr));
    let tasks = omatodo::store::Store::open(&db).unwrap().all_tasks().unwrap();
    let get = |title: &str| tasks.iter().find(|t| t.title == title).unwrap().clone();
    assert!(get("Buy paint").project.is_some());
    assert!(get("Sand floors").area.is_some());
    assert!(tasks.iter().all(|t| t.title != "Lost"));
}

#[test]
fn export_then_import_into_a_fresh_database() {
    let dir = tempfile::tempdir().unwrap();
    let (db1, db2) = (dir.path().join("one.db"), dir.path().join("two.db"));
    let (one, two, file) = (db1.to_str().unwrap(), db2.to_str().unwrap(), dir.path().join("out.json"));
    let file = file.to_str().unwrap();
    for title in [["Buy", "milk"], ["Call", "mom"]] {
        assert!(omatodo(&[&["--db", one, "add"][..], &title[..]].concat()).status.success());
    }
    let out = omatodo(&["--db", one, "export", file]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = omatodo(&["--db", two, "import", file]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Imported 2"), "{}", String::from_utf8_lossy(&out.stdout));
    let titles: Vec<String> = omatodo::store::Store::open(&db2).unwrap().all_tasks().unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["Buy milk", "Call mom"]);
    let again = omatodo(&["--db", two, "import", file]);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("empty"));
    let markdown = omatodo(&["--db", one, "export", "--markdown"]);
    assert!(String::from_utf8_lossy(&markdown.stdout).contains("- [ ] Buy milk"), "{}", String::from_utf8_lossy(&markdown.stdout));
}

#[test]
fn add_explains_markers_left_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "Score", "+1", "for", "this"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Score +1 for this") && text.contains("no project \"1\""), "{text}");
}

#[test]
fn add_creates_inbox_task() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "Buy", "milk"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Inbox"));
    let tasks = omatodo::store::Store::open(&db).unwrap().all_tasks().unwrap();
    assert_eq!(tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Buy milk"]);
    assert_eq!(tasks[0].start, omatodo::domain::task::Start::Inbox);
}

#[test]
fn add_with_date_schedules() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let out = Command::new(env!("CARGO_BIN_EXE_omatodo"))
        .args(["--db", db.to_str().unwrap(), "add", "--notes", "two bags", "Pay", "rent", "tomorrow"])
        .env("OMATODO_NOW", "2026-10-10T10:00")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let task = omatodo::store::Store::open(&db).unwrap().all_tasks().unwrap().pop().unwrap();
    assert_eq!((task.title.as_str(), task.notes.as_str()), ("Pay rent", "two bags"));
    assert_eq!(task.start_date, omatodo::domain::day::from_text("2026-10-11"));
}

#[test]
fn add_without_title_exits_2() {
    let out = omatodo(&["add"]);
    assert_eq!(out.status.code(), Some(2));
}

/// `omatodo` with an empty config directory, so defaults apply whatever the machine has.
fn omatodo_fresh(config: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_omatodo"));
    command.env("XDG_CONFIG_HOME", config).env("OMATODO_NOW", "2026-10-10T10:00");
    command
}

#[test]
fn bar_once_prints_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let db = db.to_str().unwrap();
    let read = || {
        let out = omatodo_fresh(dir.path()).args(["--db", db, "bar", "--once"]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    assert_eq!(read()["class"], "empty");
    let added = omatodo_fresh(dir.path()).args(["--db", db, "add", "Call", "mom", "today"]).output().unwrap();
    assert!(added.status.success());
    assert_eq!(read()["text"], "\u{f005} 1");
}

#[test]
fn bar_exits_when_nobody_reads() {
    use std::io::BufRead;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let mut child = omatodo_fresh(dir.path())
        .args(["--db", db.to_str().unwrap(), "bar"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    std::io::BufReader::new(child.stdout.as_mut().unwrap()).read_line(&mut first).unwrap();
    assert!(first.contains("\"empty\""), "{first}");
    drop(child.stdout.take());
    // Make the line change so it has something to write, then expect it to notice nobody reads.
    let added = omatodo_fresh(dir.path()).args(["--db", db.to_str().unwrap(), "add", "Call", "mom", "today"]).output().unwrap();
    assert!(added.status.success());
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(5) {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    panic!("omatodo bar kept running after its reader went away");
}

#[test]
fn add_without_a_terminal_keeps_new_names_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "Fix", "fence", "+Garden", "work"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Fix fence +Garden work") && text.contains("no project \"Garden\""), "{text}");
}

/// A database with sync set up in `folder`, as the settings pop-up would.
fn synced_db(dir: &std::path::Path, folder: &std::path::Path) -> std::path::PathBuf {
    let db = dir.join("omatodo.db");
    let store = omatodo::store::Store::open(&db).unwrap();
    let here = omatodo::sync::setup::Here::new(&store, dir, &omatodo::sync::fingerprint(&db));
    here.start(folder, "correct horse battery", "laptop", now_ms()).unwrap();
    db
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}


#[test]
fn sync_prints_status() {
    let (dir, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let db = synced_db(dir.path(), folder.path());
    let out = omatodo(&["--db", db.to_str().unwrap(), "sync"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Synced") && !text.contains("copied"), "{text}");
    let plain = dir.path().join("plain.db");
    let out = omatodo(&["--db", plain.to_str().unwrap(), "sync"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("Sync is off"), "{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn add_is_sent_before_exit() {
    let (dir, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let db = synced_db(dir.path(), folder.path());
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "Call mom"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // Another device joining now finds it: it went out before omatodo exited.
    let (phone, store) = (tempfile::tempdir().unwrap(), omatodo::store::Store::in_memory().unwrap());
    let here = omatodo::sync::setup::Here::new(&store, phone.path(), "phone");
    assert!(matches!(here.join(folder.path(), "correct horse battery", "phone", now_ms()).unwrap(), omatodo::sync::setup::Joined::Ready(_)));
    let titles: Vec<String> = store.all_tasks().unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["Call mom"]);
}

#[test]
fn a_hung_sync_folder_never_stops_a_reminder_or_an_add() {
    // A network share that stops answering: reading one of its files never returns.
    let (dir, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let db = synced_db(dir.path(), folder.path());
    let stuck = folder.path().join("omatodo-sync/devices/Stuck");
    std::fs::create_dir_all(&stuck).unwrap();
    assert!(Command::new("mkfifo").arg(stuck.join("device.age")).status().unwrap().success());
    let started = std::time::Instant::now();
    let out = omatodo_env(&["--db", db.to_str().unwrap(), "add", "Call mom today 9:00"], &[("OMATODO_NOW", "2026-10-12T08:00"), ("OMATODO_SYNC_PATIENCE_MS", "1500")]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(started.elapsed().as_secs() < 10, "add waited {:?}", started.elapsed());
    assert!(String::from_utf8_lossy(&out.stderr).contains("next time"), "{}", String::from_utf8_lossy(&out.stderr));
    let started = std::time::Instant::now();
    let out = omatodo_env(&["--db", db.to_str().unwrap(), "notify"], &[("OMATODO_NOW", "2026-10-12T09:01"), ("OMATODO_SYNC_PATIENCE_MS", "1500")]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(started.elapsed().as_secs() < 10, "notify waited {:?}", started.elapsed());
    let store = omatodo::store::Store::open(&db).unwrap();
    assert!(store.all_tasks().unwrap().iter().any(|t| t.title == "Call mom" && t.reminded_on.is_some()), "the reminder was given");
}

#[test]
fn quick_serve_adds_and_exits() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let mut child = omatodo_fresh(dir.path())
        .args(["--db", db.to_str().unwrap(), "quick", "--serve"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"{\"paste\":\"Water plants\"}\n{\"key\":\"Enter\"}\n").unwrap();
    let lines: Vec<String> = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap).collect();
    assert!(lines.last().unwrap().contains("\"done\":\"saved\""), "{lines:?}");
    assert!(child.wait().unwrap().success());
    let export = omatodo(&["--db", db.to_str().unwrap(), "export"]);
    assert!(String::from_utf8_lossy(&export.stdout).contains("Water plants"));

    let out = omatodo_fresh(dir.path()).args(["--db", db.to_str().unwrap(), "quick", "--serve"]).stdin(std::process::Stdio::null()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).lines().count(), 1, "one card, then the end of the input ends it");
}

/// A folder of fake programs for `quick --open`: each logs its arguments to `<name>.log`.
fn fake_programs(dir: &std::path::Path, programs: &[(&str, &str)]) {
    use std::os::unix::fs::PermissionsExt;
    for (name, answer) in programs {
        let log = dir.join(format!("{name}.log"));
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\necho '{answer}'\n", log.display());
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn open_quick(dir: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omatodo")).args(["quick", "--open"]).env("PATH", dir).output().unwrap()
}

#[test]
fn open_summons_the_overlay() {
    let dir = tempfile::tempdir().unwrap();
    fake_programs(dir.path(), &[("omarchy-shell", "ok"), ("omarchy-launch-tui", "")]);
    let out = open_quick(dir.path());
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(std::fs::read_to_string(dir.path().join("omarchy-shell.log")).unwrap().trim(), "shell summon omatodo");
    assert!(!dir.path().join("omarchy-launch-tui.log").exists());
}

#[test]
fn open_falls_back_when_the_plugin_is_unknown() {
    let dir = tempfile::tempdir().unwrap();
    fake_programs(dir.path(), &[("omarchy-shell", "unknown"), ("omarchy-launch-tui", "")]);
    let out = open_quick(dir.path());
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let launched = std::fs::read_to_string(dir.path().join("omarchy-launch-tui.log")).unwrap();
    assert_eq!(launched.trim(), format!("--app-id=org.omarchy.omatodo-quick {} quick", env!("CARGO_BIN_EXE_omatodo")));
}

#[test]
fn open_falls_back_without_a_shell() {
    let dir = tempfile::tempdir().unwrap();
    fake_programs(dir.path(), &[("omarchy-launch-tui", "")]);
    let out = open_quick(dir.path());
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(dir.path().join("omarchy-launch-tui.log").exists());
}

#[test]
fn open_without_omarchy_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let out = open_quick(dir.path());
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("omatodo quick"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn open_with_another_database_uses_the_window() {
    let dir = tempfile::tempdir().unwrap();
    fake_programs(dir.path(), &[("omarchy-shell", "ok"), ("omarchy-launch-tui", "")]);
    let out = Command::new(env!("CARGO_BIN_EXE_omatodo")).args(["--db", "/tmp/other.db", "quick", "--open"]).env("PATH", dir.path()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!dir.path().join("omarchy-shell.log").exists(), "the overlay always uses the usual database");
    let launched = std::fs::read_to_string(dir.path().join("omarchy-launch-tui.log")).unwrap();
    assert_eq!(launched.trim(), format!("--app-id=org.omarchy.omatodo-quick {} --db /tmp/other.db quick", env!("CARGO_BIN_EXE_omatodo")));
}

#[test]
fn a_damaged_database_says_where_the_backups_are() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    std::fs::write(&db, b"SQLite format 3\0 and then nothing that makes sense, for a while longer").unwrap();
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "x"]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("can't be read") && said.contains(&dir.path().join("backups").display().to_string()), "{said}");
    assert!(!said.contains("Error code"), "{said}");
}

#[test]
fn a_read_only_database_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    assert!(omatodo(&["--db", db.to_str().unwrap(), "add", "first"]).status.success());
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o444)).unwrap();
    let out = omatodo(&["--db", db.to_str().unwrap(), "add", "second"]);
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("can't write to") && said.contains("omatodo.db"), "{said}");
}
