use super::*;
use crate::app::{App, AppEvent};
use crate::config::Config;
use crate::store::Store;
use crate::theme::Theme;
use chrono::{DateTime, Local, TimeZone};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

fn now() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 10, 9, 10, 0, 0).single().unwrap()
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        let code = if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) };
        app.handle(AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)), now());
    }
}

fn seeded() -> App {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "1nBuy milk\n2nWrite spec\nnRead\ne");
    app
}

fn render(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut state = UiState::default();
    terminal.draw(|frame| draw(frame, app, &mut state)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        let mut skip = 0;
        for x in 0..buffer.area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let symbol = buffer[(x, y)].symbol();
            skip = unicode_width::UnicodeWidthStr::width(symbol).saturating_sub(1);
            text.push_str(symbol);
        }
        text.push('\n');
    }
    text
}

#[test]
fn renders_main_screen() {
    let app = seeded();
    let screen = render(&app, 80, 20);
    for expected in ["Inbox", "Today", "Upcoming", "Anytime", "Someday", "Logbook", "Trash", "Write spec", "This Evening", "Read", "help"] {
        assert!(screen.contains(expected), "missing {expected:?} in\n{screen}");
    }
    assert!(!screen.contains("Buy milk"), "Inbox task not shown in Today");
}

#[test]
fn renders_wide_titles_without_overflow() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "2n日本語のとても長いタイトル🙂🙂🙂 with a very long English tail that keeps going and going\n");
    let screen = render(&app, 60, 10);
    assert!(screen.contains('…'), "{screen}");
    assert!(screen.contains("日本語"), "{screen}");
}

#[test]
fn renders_tiny_terminal() {
    let app = seeded();
    let narrow = render(&app, 40, 10);
    assert!(narrow.contains("Write spec"), "{narrow}");
    assert!(!narrow.contains("Someday"), "sidebar hidden when narrow:\n{narrow}");
    render(&app, 1, 1);
    render(&app, 0, 0);
    render(&app, 200, 3);
}

#[test]
fn help_overlay_lists_keys() {
    let mut app = seeded();
    keys(&mut app, "?");
    let screen = render(&app, 100, 40);
    for expected in ["Keys", "Today", "This Evening", "Someday", "Log completed", "Empty Trash"] {
        assert!(screen.contains(expected), "missing {expected:?} in\n{screen}");
    }
}

#[test]
fn when_prompt_previews_parsed_date() {
    let mut app = seeded();
    keys(&mut app, "wfri");
    let screen = render(&app, 80, 20);
    assert!(screen.contains("When"), "{screen}");
    assert!(screen.contains("Fri, Oct 16"), "{screen}");
}

#[test]
fn ascii_icons_option() {
    let config = Config { icons: crate::config::Icons::Ascii, ..Config::default() };
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now()).unwrap();
    keys(&mut app, "2nPlain\n");
    let screen = render(&app, 80, 12);
    assert!(screen.contains("[ ] Plain"), "{screen}");
}

#[test]
fn scrolls_to_keep_cursor_visible() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "1");
    for i in 0..30 {
        keys(&mut app, &format!("nItem {i:02}\n"));
    }
    let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
    let mut state = UiState::default();
    terminal.draw(|f| draw(f, &app, &mut state)).unwrap();
    let screen: String = terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(screen.contains("Item 29"), "{screen}");
    keys(&mut app, "kk");
    terminal.draw(|f| draw(f, &app, &mut state)).unwrap();
    let screen: String = terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect();
    assert!(screen.contains("Item 29"), "moving up a little keeps the view:\n{screen}");
}

#[test]
fn empty_upcoming_days_are_compact() {
    let mut app = seeded();
    keys(&mut app, "3");
    let screen = render(&app, 80, 14);
    let lines: Vec<&str> = screen.lines().collect();
    let tomorrow = lines.iter().position(|l| l.contains("Tomorrow")).unwrap();
    assert!(lines[tomorrow + 1].contains("Sun 11"), "no spacer between empty days:\n{screen}");
}
