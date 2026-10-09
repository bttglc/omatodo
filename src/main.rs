//! omagtd: a keyboard-only GTD to-do list for the terminal, themed by Omarchy.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;

use omagtd::app::{App, AppEvent, ClickTarget};
use omagtd::clock::Clock;
use omagtd::config::Config;
use omagtd::store::Store;
use omagtd::theme::{self, Theme};
use omagtd::ui::{self, UiState};

const USAGE: &str = "\
omagtd — a keyboard-only GTD to-do list for the terminal, themed by Omarchy

Usage: omagtd [--db PATH] [notify]

Commands:
  (none)         Open the to-do list
  notify         Send due reminders as desktop notifications (run every minute by install.sh's timer)

Options:
  --db PATH      Use this database (default: $XDG_DATA_HOME/omagtd/omagtd.db)
  -h, --help     Show this help
  -V, --version  Show the version

Environment:
  OMAGTD_NOW=2026-10-12T09:00   Pretend it is this local time (for trying day changes)

Config: $XDG_CONFIG_HOME/omagtd/config.toml (logbook = immediately|daily|manual, icons = nerd|ascii)
Press ? inside omagtd for keys.
";

/// How often to re-check the day (midnight rollover, daily Logbook).
const TICK: Duration = Duration::from_secs(30);

/// Events reaching the main loop. Mouse events stay raw until the loop can resolve them
/// against what was last drawn.
enum Input {
    App(AppEvent),
    Mouse(MouseEvent),
}

enum Command {
    Run { db: Option<PathBuf> },
    Notify { db: Option<PathBuf> },
    Help,
    Version,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut db = None;
    let mut notify = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
            "notify" => notify = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(if notify { Command::Notify { db } } else { Command::Run { db } })
}

fn default_db_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .context("neither XDG_DATA_HOME nor HOME is set")?;
    let dir = base.join("omagtd");
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    Ok(dir.join("omagtd.db"))
}

fn main() -> ExitCode {
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("omagtd: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Help => {
            print!("{USAGE}");
            Ok(())
        }
        Command::Version => {
            println!("omagtd {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::Run { db } => run(db),
        Command::Notify { db } => notify(db),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omagtd: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn open_store(db: Option<PathBuf>) -> Result<Store> {
    let path = match db {
        Some(path) => path,
        None => default_db_path()?,
    };
    Store::open(&path)
}

/// Sends due reminders once and exits.
fn notify(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    let now = clock.now();
    for task in store.due_reminders(now.naive_local())? {
        let time = task.reminder.map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
        if omagtd::notify::send(&task.title, &format!("Reminder · {time}")) {
            store.mark_reminded(task.id, now.date_naive())?;
        }
    }
    Ok(())
}

fn run(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    let (config, config_warning) = Config::load();
    let (theme, theme_warning) = Theme::load();
    let mut app = App::new(store, config, theme, clock.now())?;
    app.set_status(config_warning.or(theme_warning));
    app.set_notifier(Box::new(|title: &str, body: &str| {
        omagtd::notify::send(title, body);
    }));

    let (tx, rx) = mpsc::channel();
    spawn_input(tx.clone());
    spawn_ticker(tx.clone());
    let theme_tx = tx.clone();
    let _watcher = theme::watch::spawn(move || {
        let _ = theme_tx.send(Input::App(AppEvent::ThemeChanged));
    });

    // ratatui::init enters raw mode + the alternate screen and restores them on panic;
    // mouse capture is ours to undo, on panic as well as on exit.
    let mut terminal = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture)?;
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
        previous_hook(info);
    }));

    let mut ui_state = UiState::default();
    let result = (|| -> Result<()> {
        loop {
            terminal.draw(|frame| ui::draw(frame, &app, &mut ui_state))?;
            let Ok(input) = rx.recv() else { return Ok(()) };
            dispatch(&mut app, &ui_state, input, &clock);
            // Drain whatever else is queued before redrawing (key repeat, paste).
            while let Ok(input) = rx.try_recv() {
                dispatch(&mut app, &ui_state, input, &clock);
            }
            if app.should_quit() {
                return Ok(());
            }
        }
    })();
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn dispatch(app: &mut App, ui_state: &UiState, input: Input, clock: &Clock) {
    let event = match input {
        Input::App(event) => event,
        Input::Mouse(mouse) => match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                AppEvent::Click(ui_state.hit(mouse.column, mouse.row).unwrap_or(ClickTarget::Elsewhere))
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => AppEvent::Scroll {
                sidebar: ui_state.over_sidebar(mouse.column, mouse.row),
                down: mouse.kind == MouseEventKind::ScrollDown,
            },
            _ => return,
        },
    };
    app.handle(event, clock.now());
}

fn spawn_input(tx: mpsc::Sender<Input>) {
    thread::spawn(move || {
        loop {
            let input = match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => Input::App(AppEvent::Key(key)),
                Ok(Event::Mouse(mouse)) => Input::Mouse(mouse),
                Ok(Event::Resize(..)) => Input::App(AppEvent::Resize),
                Ok(_) => continue,
                Err(_) => return,
            };
            if tx.send(input).is_err() {
                return;
            }
        }
    });
}

fn spawn_ticker(tx: mpsc::Sender<Input>) {
    thread::spawn(move || {
        loop {
            thread::sleep(TICK);
            if tx.send(Input::App(AppEvent::Tick)).is_err() {
                return;
            }
        }
    });
}
