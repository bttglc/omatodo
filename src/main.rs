//! omatodo: a keyboard-only to-do list for the terminal, themed by Omarchy.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use ratatui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use ratatui::crossterm::execute;

use omatodo::app::{App, AppEvent};
use omatodo::clock::Clock;
use omatodo::config::Config;
use omatodo::store::Store;
use omatodo::theme::{self, Theme};
use omatodo::ui::{self, UiState};

const USAGE: &str = "\
omatodo — a keyboard-only to-do list for the terminal, themed by Omarchy

Usage: omatodo [--db PATH] [quick [--serve | --open] | notify | sync | bar [--once] | export … | import FILE | add [--notes TEXT] [--when WHEN] [--project NAME] [--area NAME] TITLE…]

Commands:
  (none)         Open the to-do list
  quick          One-line quick entry window (bound to SUPER+ALT+T by install.sh)
  quick --open   Quick entry over the screen (the Omarchy shell), else in a small terminal window
  quick --serve  Quick entry for the Omarchy overlay: keys in, the card out, as JSON lines
  add TITLE…     Add a to-do, read like a title typed in omatodo: +project %area #tag anywhere,
                 a schedule at the end (\"Standup weekdays 9:30 by fri\"), or pass --when;
                 --project / --area file it without a marker
  bar [--once]   Today for the Omarchy bar or Waybar: a JSON line now and whenever it changes
  notify         Send due reminders as desktop notifications (run every minute by install.sh's timer)
  sync           Sync now through the folder set up in settings, and say how it went
  export [--markdown] [FILE]
                 Write everything as JSON (or a readable Markdown outline) to FILE or stdout
  import FILE    Read a JSON export into an empty database (use --db with a new file)

Options:
  --db PATH      Use this database (default: $XDG_DATA_HOME/omatodo/omatodo.db)
  -h, --help     Show this help
  -V, --version  Show the version

Environment:
  OMATODO_NOW=2026-10-12T09:00   Pretend it is this local time (for trying day changes)

Config: $XDG_CONFIG_HOME/omatodo/config.toml — press , in omatodo to change settings
Press ? inside omatodo for keys.
";

/// How often to look for changes from other windows (and the minute and day rolling over).
const TICK: Duration = Duration::from_secs(1);

enum Command {
    Run { db: Option<PathBuf> },
    Notify { db: Option<PathBuf> },
    Sync { db: Option<PathBuf> },
    Quick { db: Option<PathBuf> },
    QuickServe { db: Option<PathBuf> },
    QuickOpen { db: Option<PathBuf> },
    Add { db: Option<PathBuf>, title: String, notes: String, when: Option<String>, project: Option<String>, area: Option<String> },
    Export { db: Option<PathBuf>, markdown: bool, file: Option<PathBuf> },
    Import { db: Option<PathBuf>, file: PathBuf },
    Bar { db: Option<PathBuf>, once: bool },
    Help,
    Version,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut db = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
            "notify" => {
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        other => return Err(format!("notify takes no arguments (got {other})")),
                    }
                }
                return Ok(Command::Notify { db });
            }
            "sync" => {
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        other => return Err(format!("sync takes no arguments (got {other})")),
                    }
                }
                return Ok(Command::Sync { db });
            }
            "quick" => {
                let mut mode: Option<&str> = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--serve" if mode.is_none() => mode = Some("--serve"),
                        "--open" if mode.is_none() => mode = Some("--open"),
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        other => return Err(format!("quick takes --serve or --open (got {other})")),
                    }
                }
                return Ok(match mode {
                    Some("--serve") => Command::QuickServe { db },
                    Some("--open") => Command::QuickOpen { db },
                    _ => Command::Quick { db },
                });
            }
            "export" => {
                let (mut markdown, mut file) = (false, None);
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--markdown" => markdown = true,
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        _ if file.is_none() => file = Some(PathBuf::from(arg)),
                        other => return Err(format!("export takes one file (got {other})")),
                    }
                }
                return Ok(Command::Export { db, markdown, file });
            }
            "bar" => {
                let mut once = false;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--once" => once = true,
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        other => return Err(format!("bar takes --once (got {other})")),
                    }
                }
                return Ok(Command::Bar { db, once });
            }
            "import" => {
                let mut file = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
                        _ if file.is_none() => file = Some(PathBuf::from(arg)),
                        other => return Err(format!("import takes one file (got {other})")),
                    }
                }
                let file = file.ok_or("import needs a file (made by omatodo export)")?;
                return Ok(Command::Import { db, file });
            }
            "add" => {
                let (mut words, mut notes, mut when, mut project, mut area) = (Vec::new(), String::new(), None, None, None);
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--notes" => notes = args.next().ok_or("--notes needs text")?,
                        "--when" => when = Some(args.next().ok_or("--when needs a value")?),
                        "--project" => project = Some(args.next().ok_or("--project needs a name")?),
                        "--area" => area = Some(args.next().ok_or("--area needs a name")?),
                        _ => words.push(arg),
                    }
                }
                let title = words.join(" ");
                if title.trim().is_empty() {
                    return Err("add needs a title".to_string());
                }
                return Ok(Command::Add { db, title, notes, when, project, area });
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Command::Run { db })
}

/// Where the database lives unless `--db` says otherwise.
fn default_db_location() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("omatodo").join("omatodo.db"))
}

fn default_db_path() -> Result<PathBuf> {
    let path = default_db_location().context("neither XDG_DATA_HOME nor HOME is set")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    Ok(path)
}

fn main() -> ExitCode {
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("omatodo: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let database = database_of(&command);
    let result = match command {
        Command::Help => {
            print!("{USAGE}");
            Ok(())
        }
        Command::Version => {
            println!("omatodo {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::Run { db } => run(db),
        Command::Notify { db } => notify(db),
        Command::Sync { db } => sync(db),
        Command::Export { db, markdown, file } => export(db, markdown, file),
        Command::Import { db, file } => import(db, &file),
        Command::Bar { db, once } => bar(db, once),
        Command::Quick { db } => quick(db),
        Command::QuickServe { db } => quick_serve(db),
        Command::QuickOpen { db } => quick_open(db),
        Command::Add { db, title, notes, when, project, area } => {
            let entry = omatodo::capture::Entry {
                title: &title,
                notes: &notes,
                when: when.as_deref(),
                project: project.as_deref(),
                area: area.as_deref(),
            };
            add(db, &entry)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            match database.and_then(|path| omatodo::store::explain(&e, &path)) {
                Some(plain) => eprintln!("omatodo: {plain}"),
                None => eprintln!("omatodo: {e:#}"),
            }
            ExitCode::from(1)
        }
    }
}

/// The database a command works on, to explain an error about it (no folder is made here).
fn database_of(command: &Command) -> Option<PathBuf> {
    let db = match command {
        Command::Run { db }
        | Command::Notify { db }
        | Command::Sync { db }
        | Command::Quick { db }
        | Command::QuickServe { db }
        | Command::QuickOpen { db }
        | Command::Add { db, .. }
        | Command::Export { db, .. }
        | Command::Import { db, .. }
        | Command::Bar { db, .. } => db.clone(),
        Command::Help | Command::Version => return None,
    };
    db.or_else(default_db_location)
}

/// The full-screen views need a terminal on both ends; without one ratatui would panic.
fn require_terminal() -> Result<()> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        Ok(())
    } else {
        anyhow::bail!("omatodo needs a terminal; from scripts use `omatodo add …`")
    }
}

fn db_path(db: Option<PathBuf>) -> Result<PathBuf> {
    match db {
        Some(path) => Ok(path),
        None => default_db_path(),
    }
}

fn open_store(db: Option<PathBuf>) -> Result<Store> {
    Store::open(&db_path(db)?)
}

/// Today for the bar: a JSON line now and whenever it changes (just one with `--once`). It ends
/// when nobody reads it any more.
fn bar(db: Option<PathBuf>, once: bool) -> Result<()> {
    use std::io::Write;
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let mut watcher = omatodo::bar::Watcher::new(db_path(db)?, Config::load().0);
    let mut out = std::io::stdout().lock();
    loop {
        if let Some(line) = watcher.poll(clock.now())
            && writeln!(out, "{line}").and_then(|_| out.flush()).is_err()
        {
            return Ok(());
        }
        if once {
            return Ok(());
        }
        thread::sleep(TICK);
    }
}

/// Today's backup, if it isn't there yet; problems are reported, never fatal.
fn backup(store: &Store, path: &std::path::Path, today: chrono::NaiveDate) -> Option<String> {
    omatodo::backup::backup_if_due(store, path, today).err().map(|e| format!("Backup failed: {e:#}"))
}

/// Writes everything as JSON (or a Markdown outline) to a file or stdout.
fn export(db: Option<PathBuf>, markdown: bool, file: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    let text = if markdown {
        omatodo::export::export_markdown(&store, clock.now().date_naive())?
    } else {
        omatodo::export::export_json(&store)?
    };
    match file {
        Some(path) => {
            use std::io::Write;
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(&path).with_context(|| format!("cannot write {}", path.display()))?;
            f.write_all(text.as_bytes()).with_context(|| format!("cannot write {}", path.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
            }
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Reads an export into an empty database.
fn import(db: Option<PathBuf>, file: &std::path::Path) -> Result<()> {
    let store = open_store(db)?;
    let json = std::fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let count = omatodo::export::import_json(&store, &json)?;
    println!("Imported {count} to-dos, projects and headings");
    Ok(())
}

/// Adds one to-do from the command line (quick capture from any shell or keybinding).
fn add(db: Option<PathBuf>, entry: &omatodo::capture::Entry) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    // Creating a project, area or tag asks first: on a terminal, or else the markers stay text.
    let mut ask = |question: &str| {
        use std::io::{BufRead, IsTerminal, Write};
        if !std::io::stdin().is_terminal() {
            return false;
        }
        eprint!("{question} [Y/n] ");
        let _ = std::io::stderr().flush();
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer).is_ok() && matches!(answer.trim(), "" | "y" | "Y" | "yes" | "Yes")
    };
    let added = omatodo::capture::add(&store, entry, clock.now(), Config::load().0.date_order, &mut ask)?;
    println!("Added \u{201c}{}\u{201d} → {}", added.title(), added.destination());
    for note in &added.parsed.notes {
        println!("  {note}");
    }
    send_before_exit(&store, &path, clock.now());
    Ok(())
}

/// The colors omatodo shows here (for the phone).
fn palettes() -> omatodo::sync::format::ThemeFile {
    let config = Config::load().0;
    omatodo::theme::palettes(config.shown_theme(system_light(&config)).as_deref())
}

/// Whether the system prefers light; asked only when the settings follow it (it runs `gsettings`).
fn system_light(config: &Config) -> bool {
    config.theme == omatodo::config::ThemeChoice::System && theme::scheme::prefers_light()
}

/// A short-lived command sends what it changed before it exits (the window may be closed).
/// It waits a while for the round, never for good: a sync folder that stops answering (a network
/// share) must not hang a script, quick entry or the reminder timer. What wasn't sent goes next time.
fn send_before_exit(store: &Store, path: &std::path::Path, now: chrono::DateTime<chrono::Local>) {
    // Fast path when sync is off: avoid reading themes/spawning a second DB connection.
    if store.sync_state("folder").ok().flatten().is_none() {
        return;
    }
    let patience = std::env::var("OMATODO_SYNC_PATIENCE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let (done, wait) = mpsc::channel();
    let (db, now_ms, theme) = (path.to_path_buf(), now.timestamp_millis(), palettes());
    // Its own connection: the round may still be running when this process exits.
    thread::spawn(move || {
        let result = Store::open(&db).and_then(|store| omatodo::sync::run_once(&store, &db, now_ms, Some(&theme)));
        let _ = done.send(result);
    });
    match wait.recv_timeout(Duration::from_millis(patience)) {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("omatodo: sync: {e:#}"),
        Err(_) => eprintln!("omatodo: sync: the sync folder isn't answering; this change goes out next time"),
    }
}

/// `omatodo sync`: one round now, and how it went.
fn sync(db: Option<PathBuf>) -> Result<()> {
    use omatodo::sync::engine::Pause;
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    let now = clock.now();
    let Some(report) = omatodo::sync::run_once(&store, &path, now.timestamp_millis(), Some(&palettes()))? else {
        println!("Sync is off: turn it on in omatodo's settings (press , then Sync).");
        return Ok(());
    };
    println!("Synced: sent {}, received {}", report.sent, report.applied);
    if let Ok(Ok(Some(engine))) = omatodo::sync::open(&store, &path) {
        for device in engine.devices()? {
            let when = device.active_ms.map_or_else(|| "never synced".to_string(), |ms| ago(now.timestamp_millis(), ms));
            let waiting = if device.waiting > 0 { format!(" · {} updates waiting for it", device.waiting) } else { String::new() };
            println!("  {} · {when}{waiting}", device.name);
        }
    }
    match report.paused {
        None => {}
        Some(Pause::FolderMissing) => println!("Paused: the sync folder isn't there (changes wait here)."),
        Some(Pause::NewerFormat { .. }) => println!("Paused: another device runs a newer omatodo. Update omatodo here."),
        Some(Pause::MassChange { removed, .. }) => println!("Paused: another device's changes would remove {removed} items. Open omatodo to decide."),
        Some(Pause::Returning(_)) => println!("Paused: this device needs to catch up. Open omatodo to choose how."),
        Some(Pause::CopiedDatabase) => println!("Off here: this database was copied from another device. Set sync up again in omatodo."),
    }
    if report.skipped > 0 {
        println!("  {} changes from other devices couldn't be used.", report.skipped);
    }
    for (device, n) in &report.unreadable {
        println!("  A file from {device} (number {n}) couldn't be read yet.");
    }
    Ok(())
}

/// "2 min ago", "3 h ago", "Oct 2".
fn ago(now_ms: i64, then_ms: i64) -> String {
    let minutes = now_ms.saturating_sub(then_ms).max(0) / 60_000;
    match minutes {
        0 => "just now".to_string(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => chrono::DateTime::from_timestamp_millis(then_ms).map_or_else(String::new, |t| t.with_timezone(&chrono::Local).format("%b %-d").to_string()),
    }
}

/// Restores raw mode, alternate screen, and bracketed paste whenever it drops (normal return or
/// early `?`). The mouse stays the terminal's: omatodo is keyboard only.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<(ratatui::DefaultTerminal, Self)> {
        static HOOK: std::sync::Once = std::sync::Once::new();
        let terminal = ratatui::init();
        HOOK.call_once(|| {
            let previous_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let _ = execute!(std::io::stdout(), DisableBracketedPaste);
                previous_hook(info);
            }));
        });
        let guard = Self;
        execute!(std::io::stdout(), EnableBracketedPaste)?;
        Ok((terminal, guard))
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(std::io::stdout(), DisableBracketedPaste);
        ratatui::restore();
    }
}

/// The floating quick-entry window: one line, live preview, Enter saves and closes.
fn quick(db: Option<PathBuf>) -> Result<()> {
    use omatodo::capture::{Quick, QuickOutcome};

    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    require_terminal()?;
    let config = Config::load().0;
    let (theme, _) = Theme::load_choice(config.shown_theme(system_light(&config)).as_deref());
    let places = omatodo::capture::places(&store)?;
    let mut quick = Quick { order: config.date_order, places, ..Quick::default() };
    let saved = {
        let (mut terminal, _guard) = TerminalGuard::enter()?;
        loop {
            let today = clock.now().date_naive();
            terminal.draw(|frame| ui::draw_quick(frame, &quick, &theme, today))?;
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match quick.handle(key, &store, clock.now())? {
                    QuickOutcome::Continue => {}
                    QuickOutcome::Saved(_) => break true,
                    QuickOutcome::Quit => break false,
                },
                Event::Paste(text) => quick.paste(&text),
                _ => {}
            }
        }
    };
    if saved {
        send_before_exit(&store, &path, clock.now());
    }
    Ok(())
}

/// Opens quick entry: the Omarchy shell's overlay when the shell answers, else the window in a
/// terminal (no shell, the plugin off or not installed, or another database than the usual one,
/// which the overlay never uses).
fn quick_open(db: Option<PathBuf>) -> Result<()> {
    use std::os::unix::process::CommandExt;

    let summoned = db.is_none()
        && std::process::Command::new("omarchy-shell")
        .args(["shell", "summon", "omatodo"])
        .stderr(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "ok");
    if summoned {
        return Ok(());
    }
    let me = std::env::current_exe().context("cannot find omatodo itself")?;
    let mut window = std::process::Command::new("omarchy-launch-tui");
    window.arg("--app-id=org.omarchy.omatodo-quick").arg(&me);
    if let Some(db) = db {
        window.arg("--db").arg(db);
    }
    let error = window.arg("quick").exec();
    Err(error).context("no Omarchy here to open quick entry in; run omatodo quick in a terminal")
}

/// Quick entry for the Omarchy overlay: the same `Quick` as the window, over stdin and stdout.
fn quick_serve(db: Option<PathBuf>) -> Result<()> {
    use omatodo::serve::{serve, Done, Session, DEFAULT_WIDTH};

    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    let config = Config::load().0;
    let (theme, _) = Theme::load_choice(config.shown_theme(system_light(&config)).as_deref());
    let places = omatodo::capture::places(&store)?;
    let quick = omatodo::capture::Quick { order: config.date_order, places, ..omatodo::capture::Quick::default() };
    let mut session = Session { quick, store: &store, theme, width: DEFAULT_WIDTH };
    let clipboard = || {
        use std::io::Read;
        const MAX_PASTE: u64 = 64 * 1024;
        let mut child = std::process::Command::new("wl-paste")
            .arg("--no-newline")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        let mut buf = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            let _ = stdout.take(MAX_PASTE + 1).read_to_end(&mut buf);
        }
        if buf.len() as u64 > MAX_PASTE {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        let status = child.wait().ok()?;
        status.success().then(|| String::from_utf8_lossy(&buf).into_owned())
    };
    let done = serve(&mut session, std::io::stdin().lock(), std::io::stdout().lock(), &|| clock.now(), &clipboard)?;
    // The overlay has closed by now; the new to-do goes to the other devices on the way out.
    if done == Some(Done::Saved) {
        send_before_exit(&store, &path, clock.now());
    }
    Ok(())
}

/// Sends due reminders once and exits.
fn notify(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    let now = clock.now();
    if let Some(problem) = backup(&store, &path, now.date_naive()) {
        eprintln!("omatodo: {problem}");
    }
    // The window may be closed: bring in other devices' changes (and send this one's), then make
    // today's repeating to-dos, so their reminders can fire.
    send_before_exit(&store, &path, now);
    store.run_repeats(now.date_naive(), now.timestamp())?;
    omatodo::notify::deliver(&store, &Config::load().0, now.naive_local(), omatodo::notify::send)?;
    Ok(())
}

fn run(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = db_path(db)?;
    let store = Store::open(&path)?;
    require_terminal()?;
    let backup_problem = backup(&store, &path, clock.now().date_naive());
    let (config, config_warning) = Config::load();
    let light = system_light(&config);
    let (theme, theme_warning) = Theme::load_choice(config.shown_theme(light).as_deref());
    let following_system = config.theme == omatodo::config::ThemeChoice::System;
    let mut app = App::new(store, config, theme, clock.now())?;
    app.handle(AppEvent::SchemeChanged(light), clock.now());
    if let Some(path) = omatodo::config::config_path() {
        app.set_config_path(path);
    }
    app.set_status(config_warning.or(theme_warning).or(backup_problem));
    app.set_sync_context(omatodo::sync::data_dir_of(&path), omatodo::sync::fingerprint(&path));
    match omatodo::sync::open(app.store_for_sync(), &path) {
        Ok(Ok(engine)) => app.set_sync(engine),
        Ok(Err(_)) => app.ask_copied(),
        Err(e) => app.set_status(Some(format!("Sync: {e:#}"))),
    }
    app.set_notifier(Box::new(omatodo::notify::send));

    let (tx, rx) = mpsc::channel();
    let input = InputGate::default();
    spawn_input(tx.clone(), input.clone());
    spawn_ticker(tx.clone());
    // Network work (holidays) runs on its own thread and comes back as an event.
    let jobs_tx = tx.clone();
    app.set_jobs(Box::new(move |job| {
        let tx = jobs_tx.clone();
        thread::spawn(move || {
            use omatodo::holidays::{curl_fetch, fetch_countries, fetch_year};
            let event = match job {
                omatodo::app::Job::Countries => AppEvent::CountriesFetched(fetch_countries(curl_fetch)),
                omatodo::app::Job::Holidays { country, year } => {
                    let result = fetch_year(curl_fetch, &country, year);
                    AppEvent::HolidaysFetched { country, year, result }
                }
            };
            let _ = tx.send(event);
        });
    }));
    // Sync rounds run on their own thread and connection: a slow sync folder (a network share)
    // never freezes the window. A drop guard notifies the UI even if the thread panics.
    struct SyncGuard(Option<mpsc::Sender<AppEvent>>);
    impl Drop for SyncGuard {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(AppEvent::Synced(Err("sync stopped unexpectedly".to_string())));
            }
        }
    }
    let rounds_tx = tx.clone();
    let rounds_db = path.clone();
    app.set_sync_runner(Box::new(move |round| {
        let (tx, db) = (rounds_tx.clone(), rounds_db.clone());
        thread::spawn(move || {
            let mut guard = SyncGuard(Some(tx));
            let result = Store::open(&db)
                .and_then(|store| omatodo::sync::run_once(&store, &db, round.now_ms, Some(&round.palettes)))
                .map(Option::unwrap_or_default)
                .map_err(|e| format!("{e:#}"));
            if let Some(tx) = guard.0.take() {
                let _ = tx.send(AppEvent::Synced(result));
            }
        });
    }));
    app.holidays_at_start();
    let theme_tx = tx.clone();
    let _watcher = theme::watch::spawn(move || {
        let _ = theme_tx.send(AppEvent::ThemeChanged);
    });
    // The system's light or dark preference, watched only while the theme follows it.
    let scheme_tx = tx.clone();
    let watch_scheme = move || {
        let tx = scheme_tx.clone();
        theme::scheme::watch(move |light| {
            let _ = tx.send(AppEvent::SchemeChanged(light));
        })
    };
    let mut _scheme_watch = if following_system { watch_scheme() } else { None };
    let sync_tx = tx.clone();
    let watch = move |root: &std::path::Path| {
        let tx = sync_tx.clone();
        omatodo::watch::spawn(root, move || {
            let _ = tx.send(AppEvent::SyncFolderChanged);
        })
    };
    let mut _sync_watcher = app.sync_folder().and_then(|root| watch(&root));

    let (mut terminal, _guard) = TerminalGuard::enter()?;

    let mut ui_state = UiState::default();
    let mut dirty = true;
    // An install while omatodo runs leaves this window on the old version: say so.
    let binary = omatodo::update::BinaryWatch::current();
    let mut checked = std::time::Instant::now();
    loop {
        if std::mem::take(&mut dirty) {
            terminal.draw(|frame| ui::draw(frame, &app, &mut ui_state))?;
        }
        let Ok(event) = rx.recv() else { return Ok(()) };
        if checked.elapsed() >= Duration::from_secs(60) {
            checked = std::time::Instant::now();
            if !app.updated() && binary.as_ref().is_some_and(|b| b.changed()) {
                app.set_updated();
                dirty = true;
            }
        }
        dirty |= app.handle(event, clock.now());
        // Drain whatever else is queued before redrawing (key repeat, paste).
        while let Ok(event) = rx.try_recv() {
            dirty |= app.handle(event, clock.now());
        }
        // The light and dark pair was chosen in Settings: watch the system's preference (or drop
        // the watcher when switched away from System).
        if app.wants_scheme_watch() && _scheme_watch.is_none() {
            _scheme_watch = watch_scheme();
            dirty |= app.handle(AppEvent::SchemeChanged(theme::scheme::prefers_light()), clock.now());
        } else if !app.wants_scheme_watch() && _scheme_watch.is_some() {
            _scheme_watch = None;
        }
        // Sync was turned on or off in Settings: start or drop the folder watcher.
        if let Some(root) = app.take_watch_request() {
            _sync_watcher = watch(&root);
        } else if app.sync_folder().is_none() && _sync_watcher.is_some() {
            _sync_watcher = None;
        }
        if let Some(url) = app.take_open_url()
            && let Err(e) = omatodo::links::open(&url)
        {
            app.set_status(Some(e));
            dirty = true;
        }
        if let Some(notes) = app.take_external_edit() {
            dirty = true;
            match edit_in_editor(&mut terminal, &input, &notes) {
                Ok(edited) => app.finish_external_edit(edited),
                Err(e) => app.set_status(Some(format!("Editor: {e:#}"))),
            }
        }
        if app.should_quit() {
            return Ok(());
        }
    }
}

/// Lets the main loop stop the input thread from reading while another program (`$EDITOR`)
/// owns the terminal: `paused` asks, `idle` answers.
#[derive(Clone, Default)]
struct InputGate {
    paused: Arc<AtomicBool>,
    idle: Arc<AtomicBool>,
}

impl InputGate {
    /// Stops reading input and waits (briefly) until the input thread has stopped.
    fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        for _ in 0..50 {
            if self.idle.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
    }
}

/// Hands notes to `$VISUAL`/`$EDITOR` (or nvim, or vi) and returns what the editor left.
fn edit_in_editor(terminal: &mut ratatui::DefaultTerminal, input: &InputGate, notes: &str) -> Result<String> {
    let file = private_notes_file(&std::env::temp_dir(), notes)?;
    let mut command = editor_command();
    let program = command.remove(0);
    // Nothing between pause and resume may return early, or omatodo would stop reading keys.
    input.pause();
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    let status = std::process::Command::new(&program).args(&command).arg(&file).status();
    // A fresh terminal redraws everything on its first frame without installing another panic hook.
    // (Terminal::clear would first ask the terminal for the cursor position, which can time out.)
    let _ = ratatui::crossterm::terminal::enable_raw_mode();
    let _ = execute!(std::io::stdout(), ratatui::crossterm::terminal::EnterAlternateScreen, EnableBracketedPaste);
    if let Ok(fresh) = ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout())) {
        *terminal = fresh;
    }
    input.resume();
    let edited = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    let status = status.with_context(|| format!("could not run {program}"))?;
    anyhow::ensure!(status.success(), "{program} exited with {status}");
    Ok(edited?)
}

/// The notes handed to the editor, in a file only this user can read, under a name no one can
/// guess or prepare (created new: an existing file or link there is never written through).
fn private_notes_file(dir: &std::path::Path, notes: &str) -> Result<PathBuf> {
    use std::io::Write;
    let file = dir.join(format!("omatodo-notes-{}.md", omatodo::sync::ids::new_uid()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&file)?.write_all(notes.as_bytes())?;
    Ok(file)
}

/// `$VISUAL`, then `$EDITOR` (with its arguments), then nvim if installed, else vi.
fn editor_command() -> Vec<String> {
    for var in ["VISUAL", "EDITOR"] {
        if let Ok(value) = std::env::var(var) {
            let words: Vec<String> = value.split_whitespace().map(String::from).collect();
            if !words.is_empty() {
                return words;
            }
        }
    }
    let on_path = |name: &str| {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    };
    vec![if on_path("nvim") { "nvim" } else { "vi" }.to_string()]
}

fn spawn_input(tx: mpsc::Sender<AppEvent>, gate: InputGate) {
    thread::spawn(move || {
        loop {
            // While another program owns the terminal, don't read its keys.
            if gate.paused.load(Ordering::SeqCst) {
                gate.idle.store(true, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            gate.idle.store(false, Ordering::SeqCst);
            match event::poll(Duration::from_millis(50)) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => return,
            }
            let input = match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => AppEvent::Key(key),
                Ok(Event::Resize(..)) => AppEvent::Resize,
                Ok(Event::Paste(text)) => AppEvent::Paste(text),
                Ok(_) => continue,
                Err(_) => return,
            };
            if tx.send(input).is_err() {
                return;
            }
        }
    });
}

fn spawn_ticker(tx: mpsc::Sender<AppEvent>) {
    thread::spawn(move || {
        loop {
            thread::sleep(TICK);
            if tx.send(AppEvent::Tick).is_err() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn quick_takes_its_options_and_the_db_after_it() {
        let parse = |args: &[&str]| super::parse_args(args.iter().map(|a| a.to_string()));
        assert!(matches!(parse(&["quick", "--db", "x.db"]), Ok(super::Command::Quick { db: Some(_) })));
        assert!(matches!(parse(&["quick", "--serve"]), Ok(super::Command::QuickServe { db: None })));
        assert!(matches!(parse(&["--db", "x.db", "quick", "--serve"]), Ok(super::Command::QuickServe { db: Some(_) })));
        assert!(parse(&["quick", "--frob"]).is_err());
    }

    #[test]
    fn notes_for_the_editor_are_private_and_never_reuse_a_name() {
        let dir = tempfile::tempdir().unwrap();
        let a = super::private_notes_file(dir.path(), "secret plans").unwrap();
        let b = super::private_notes_file(dir.path(), "more").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "secret plans");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}
