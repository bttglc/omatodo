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

Usage: omagtd [--db PATH] [quick | notify | add [--notes TEXT] [--when WHEN] TITLE…]

Commands:
  (none)         Open the to-do list
  quick          One-line quick entry window (bound to SUPER+ALT+T by install.sh)
  add TITLE…     Add a to-do to the Inbox; a trailing date in the title schedules it
                 (\"Pay rent tomorrow\", \"Call mom friday 9am\"), or pass --when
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
    Quick { db: Option<PathBuf> },
    Add { db: Option<PathBuf>, title: String, notes: String, when: Option<String> },
    Help,
    Version,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut db = None;
    let mut notify = false;
    let mut quick = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--db" => db = Some(PathBuf::from(args.next().ok_or("--db needs a path")?)),
            "notify" => notify = true,
            "quick" => quick = true,
            "add" => {
                let (mut words, mut notes, mut when) = (Vec::new(), String::new(), None);
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--notes" => notes = args.next().ok_or("--notes needs text")?,
                        "--when" => when = Some(args.next().ok_or("--when needs a value")?),
                        _ => words.push(arg),
                    }
                }
                let title = words.join(" ");
                if title.trim().is_empty() {
                    return Err("add needs a title".to_string());
                }
                return Ok(Command::Add { db, title, notes, when });
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(match (notify, quick) {
        (true, _) => Command::Notify { db },
        (_, true) => Command::Quick { db },
        _ => Command::Run { db },
    })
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
        Command::Quick { db } => quick(db),
        Command::Add { db, title, notes, when } => add(db, &title, &notes, when.as_deref()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omagtd: {e:#}");
            ExitCode::from(1)
        }
    }
}

/// The full-screen views need a terminal on both ends; without one ratatui would panic.
fn require_terminal() -> Result<()> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        Ok(())
    } else {
        anyhow::bail!("omagtd needs a terminal; from scripts use `omagtd add …`")
    }
}

fn open_store(db: Option<PathBuf>) -> Result<Store> {
    let path = match db {
        Some(path) => path,
        None => default_db_path()?,
    };
    Store::open(&path)
}

/// Adds one to-do from the command line (quick capture from any shell or keybinding).
fn add(db: Option<PathBuf>, title: &str, notes: &str, when: Option<&str>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    let now = clock.now();
    let (shown, _) = omagtd::capture::resolve(title, when, now.date_naive())?;
    let destination = omagtd::capture::add(&store, title, notes, when, now)?;
    println!("Added \u{201c}{shown}\u{201d} → {destination}");
    Ok(())
}

/// The floating quick-entry window: one line, live preview, Enter saves and closes.
fn quick(db: Option<PathBuf>) -> Result<()> {
    use omagtd::capture::{Quick, QuickOutcome};
    use ratatui::layout::Rect;
    use ratatui::style::{Modifier, Style};
    use ratatui::text::{Line, Span};
    use ratatui::widgets::Paragraph;

    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    require_terminal()?;
    let (theme, _) = Theme::load();
    let mut quick = Quick::default();
    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        loop {
            let today = clock.now().date_naive();
            terminal.draw(|frame| {
                let area = frame.area();
                if area.height < 3 || area.width < 10 {
                    return;
                }
                let title = Line::from(Span::styled(
                    " New to-do",
                    Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
                ));
                frame.render_widget(Paragraph::new(title), Rect::new(area.x, area.y, area.width, 1));
                let input = Line::from(vec![
                    Span::styled(" › ", Style::new().fg(theme.accent)),
                    Span::styled(quick.editor.text().to_string(), Style::new().fg(theme.bright)),
                ]);
                frame.render_widget(Paragraph::new(input), Rect::new(area.x, area.y + 1, area.width, 1));
                let cursor = 3 + unicode_width::UnicodeWidthStr::width(quick.editor.before_cursor()) as u16;
                frame.set_cursor_position((area.x + cursor.min(area.width - 1), area.y + 1));
                let preview = if quick.editor.text().trim().is_empty() {
                    "   Enter saves to the Inbox · end with a date to schedule (tomorrow, fri 9am) · Esc closes".to_string()
                } else {
                    format!("   {}", quick.preview(today))
                };
                frame.render_widget(
                    Paragraph::new(Line::styled(preview, Style::new().fg(theme.dim))),
                    Rect::new(area.x, area.y + 2, area.width, 1),
                );
            })?;
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                match quick.handle(key, &store, clock.now())? {
                    QuickOutcome::Continue => {}
                    QuickOutcome::Saved(_) | QuickOutcome::Quit => return Ok(()),
                }
            }
        }
    })();
    ratatui::restore();
    result
}

/// Sends due reminders once and exits.
fn notify(db: Option<PathBuf>) -> Result<()> {
    let clock = Clock::from_env().map_err(anyhow::Error::msg)?;
    let store = open_store(db)?;
    let now = clock.now();
    // The app may be closed: make today's repeating to-dos first, so their reminders can fire.
    store.run_repeats(now.date_naive(), now.timestamp())?;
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
    require_terminal()?;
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
