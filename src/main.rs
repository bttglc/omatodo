//! omagtd: a keyboard-only GTD to-do list for the terminal, themed by Omarchy.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use omagtd::app::{App, AppEvent};
use omagtd::clock::Clock;
use omagtd::config::Config;
use omagtd::store::Store;
use omagtd::theme::{self, Theme};
use omagtd::ui::{self, UiState};

const USAGE: &str = "\
omagtd — a keyboard-only GTD to-do list for the terminal, themed by Omarchy

Usage: omagtd [--db PATH]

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

enum Command {
    Run { db: Option<PathBuf> },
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
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Command::Run { db })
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
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omagtd: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let path = match db {
        Some(path) => path,
        None => default_db_path()?,
    };
    let store = Store::open(&path)?;
    let (config, config_warning) = Config::load();
    let (theme, theme_warning) = Theme::load();
    let mut app = App::new(store, config, theme, clock.now())?;
    app.set_status(config_warning.or(theme_warning));

    let (tx, rx) = mpsc::channel();
    spawn_input(tx.clone());
    spawn_ticker(tx.clone());
    let theme_tx = tx.clone();
    let _watcher = theme::watch::spawn(move || {
        let _ = theme_tx.send(AppEvent::ThemeChanged);
    });

    // ratatui::init enters raw mode + the alternate screen and restores them on panic.
    let mut terminal = ratatui::init();
    let mut ui_state = UiState::default();
    let result = (|| -> Result<()> {
        loop {
            terminal.draw(|frame| ui::draw(frame, &app, &mut ui_state))?;
            let Ok(event) = rx.recv() else { return Ok(()) };
            app.handle(event, clock.now());
            // Drain whatever else is queued before redrawing (key repeat, paste).
            while let Ok(event) = rx.try_recv() {
                app.handle(event, clock.now());
            }
            if app.should_quit() {
                return Ok(());
            }
        }
    })();
    ratatui::restore();
    result
}

fn spawn_input(tx: mpsc::Sender<AppEvent>) {
    thread::spawn(move || {
        loop {
            let app_event = match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => AppEvent::Key(key),
                Ok(Event::Resize(..)) => AppEvent::Resize,
                Ok(_) => continue,
                Err(_) => return,
            };
            if tx.send(app_event).is_err() {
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
