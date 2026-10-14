//! Records the window for the README's demo video: scripted sessions through the real `App`, every
//! frame's cells (character, colors, bold) as JSON lines, and quick entry's card as the overlay gets
//! it. `tools/demo/make.sh` runs this (it is ignored in a normal test run) and turns the frames into
//! video.

use std::io::Write;

use chrono::{DateTime, Local, TimeZone};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use serde_json::{json, Value};

use crate::app::{App, AppEvent};
use crate::config::Config;
use crate::store::Store;
use crate::theme::Theme;

const COLS: u16 = 100;
const ROWS: u16 = 19;

fn now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 10, 14, 9, 30, 0).single().unwrap()
}

fn theme(name: &str) -> Theme {
    let path = format!("{}/tools/demo/themes/{name}.toml", env!("CARGO_MANIFEST_DIR"));
    Theme::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn color(color: Option<Color>) -> Value {
    match color {
        Some(Color::Rgb(r, g, b)) => json!(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => Value::Null,
    }
}

/// The screen now: one entry per row, runs of cells with the same look as `[text, fg, bg, flags]`.
fn frame(app: &App) -> Value {
    let mut terminal = Terminal::new(TestBackend::new(COLS, ROWS)).unwrap();
    let mut state = crate::ui::UiState::default();
    terminal.draw(|f| crate::ui::draw(f, app, &mut state)).unwrap();
    let cursor = terminal.get_cursor_position().ok().map(|p| json!([p.x, p.y]));
    let buffer = terminal.backend().buffer().clone();
    let mut rows = Vec::new();
    for y in 0..ROWS {
        let mut runs: Vec<Value> = Vec::new();
        let mut last: Option<(Value, Value, u8)> = None;
        let mut text = String::new();
        for x in 0..COLS {
            let cell = &buffer[(x, y)];
            let mods = cell.modifier;
            let flags = u8::from(mods.contains(Modifier::BOLD))
                | (u8::from(mods.contains(Modifier::REVERSED)) << 1)
                | (u8::from(mods.contains(Modifier::CROSSED_OUT)) << 2);
            let look = (color(Some(cell.fg)), color(Some(cell.bg)), flags);
            if last.as_ref() != Some(&look) {
                if let Some((fg, bg, f)) = last.take() {
                    runs.push(json!([std::mem::take(&mut text), fg, bg, f]));
                }
                last = Some(look);
            }
            text.push_str(cell.symbol());
        }
        if let Some((fg, bg, f)) = last {
            runs.push(json!([text, fg, bg, f]));
        }
        rows.push(Value::Array(runs));
    }
    // A status message replaces the typing line: no cursor to draw then.
    let cursor = cursor.filter(|_| app.status().is_none()).unwrap_or(Value::Null);
    json!({ "rows": rows, "cursor": cursor })
}

fn key_of(c: char) -> KeyEvent {
    let code = match c {
        '\n' => KeyCode::Enter,
        '\x1b' => KeyCode::Esc,
        c => KeyCode::Char(c),
    };
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle(AppEvent::Key(key_of(c)), now());
    }
}

/// A list worth showing: a few days, projects, areas, tags, repeats and appointments.
fn seeded(theme_name: &str) -> App {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), theme(theme_name), now()).unwrap();
    // The lines a person would type (a new name is asked about once: Enter twice).
    for line in [
        "1nBuy oat milk\n",
        "nBook the dentist\n",
        "nLook into a new bike someday\n",
        "nStandup weekdays 9:30 #work\n\n",
        "nWater the plants every 3 days\n",
        "nPay rent by fri\n",
        "nGym today 18:00 #health\n\n",
        "nDinner with Sam fri 20:00\n",
        "nRenew passport oct 28\n",
        "nWrite release notes +Website relaunch %Work tomorrow\n\n",
        "nReview the new homepage +Website relaunch today\n",
        "nCall the bank about fees %Home\n\n",
    ] {
        keys(&mut app, line);
        keys(&mut app, "\x1b");
    }
    keys(&mut app, "\x1b2");
    app
}

fn write_scene(out: &mut impl Write, scene: &str, theme_name: &str, app: &App, key: &str) {
    let mut record = frame(app);
    record["scene"] = json!(scene);
    record["theme"] = json!(theme_name);
    record["key"] = json!(key);
    writeln!(out, "{record}").unwrap();
}

/// Types `text` one key at a time, writing a frame after each.
fn play(out: &mut impl Write, scene: &str, theme_name: &str, app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle(AppEvent::Key(key_of(c)), now());
        write_scene(out, scene, theme_name, app, &c.to_string());
    }
}

#[test]
#[ignore]
fn record_demo_frames() {
    let path = std::env::var("OMATODO_DEMO_FRAMES").expect("OMATODO_DEMO_FRAMES=<file>");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let main = "tokyo-night";

    // 1. Today, then one line typed: it lights up and says what it understood.
    let mut app = seeded(main);
    write_scene(&mut out, "today", main, &app, "");
    play(&mut out, "type", main, &mut app, "nCall Anna +Garden tomorrow 9am");
    play(&mut out, "type", main, &mut app, "\n\n");

    // 2. The lists.
    play(&mut out, "lists", main, &mut app, "1345");
    play(&mut out, "lists", main, &mut app, "2");

    // 3. Find anything.
    play(&mut out, "find", main, &mut app, "Fbnkfee");
    play(&mut out, "find", main, &mut app, "\n");

    // 4. The same Today in other Omarchy themes.
    for name in ["tokyo-night", "catppuccin-latte", "gruvbox", "rose-pine"] {
        let app = seeded(name);
        write_scene(&mut out, "themes", name, &app, "");
    }

    // 5. Quick entry's card, as the Omarchy overlay draws it.
    let store = Store::in_memory().unwrap();
    let mut quick = crate::capture::Quick { places: crate::capture::places(&store).unwrap(), ..Default::default() };
    let line = "Pick up the parcel +Errands tomorrow 5pm";
    for (i, c) in line.chars().enumerate() {
        quick.editor.handle(key_of(c));
        if i % 2 == 1 || i + 1 == line.chars().count() {
            let card = crate::ui::card(&quick, &theme(main), now().date_naive(), 66);
            writeln!(out, "{}", json!({ "scene": "quick", "theme": main, "card": card })).unwrap();
        }
    }
    out.flush().unwrap();
}
