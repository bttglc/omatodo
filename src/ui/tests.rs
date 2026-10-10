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
    let screen = render(&app, 120, 40);
    for expected in ["Keys", "Today", "This Evening", "Someday", "Log completed", "Empty Trash", "Settings", "Mark", "+name %name", "Open links"] {
        assert!(screen.contains(expected), "missing {expected:?} in\n{screen}");
    }
    assert!(!screen.contains("Mouse"), "keyboard only:\n{screen}");
}

#[test]
fn help_fits_the_floating_window() {
    let mut app = seeded();
    keys(&mut app, "?");
    let screen = render(&app, 100, 28);
    for expected in ["Search everything", "This help / quit", "Clear the marks", "Complete +name"] {
        assert!(screen.contains(expected), "cut off: {expected:?}\n{screen}");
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
fn when_prompt_previews_a_reminder_time() {
    let mut app = seeded();
    keys(&mut app, "wfri 9am");
    let screen = render(&app, 80, 20);
    assert!(screen.contains("Fri, Oct 16 at 09:00"), "Enter accepts this, so the preview must too:\n{screen}");
}

#[test]
fn notes_editor_wraps_long_lines() {
    let mut app = seeded();
    keys(&mut app, "N");
    keys(&mut app, "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore zebra");
    let screen = render(&app, 60, 20);
    assert!(screen.contains("lorem ipsum"), "{screen}");
    assert!(screen.contains("labore zebra"), "the end of a long line is visible:\n{screen}");
}

#[test]
fn quick_entry_keeps_the_cursor_end_in_view() {
    let mut quick = crate::capture::Quick::default();
    for c in "Write the quarterly report for the board and send it to everyone tomorrow".chars() {
        quick.editor.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let mut terminal = Terminal::new(TestBackend::new(40, 3)).unwrap();
    terminal.draw(|frame| draw_quick(frame, &quick, &Theme::ansi(), now().date_naive())).unwrap();
    let input: String = (0..40).map(|x| terminal.backend().buffer()[(x, 1)].symbol().to_string()).collect();
    assert!(input.contains("everyone tomorrow"), "{input:?}");
}

#[test]
fn status_bar_previews_a_new_todos_destination() {
    let mut app = project_world();
    keys(&mut app, "1nBuy tiles +kit tomorrow");
    let screen = render(&app, 90, 20);
    assert!(screen.contains("→ Kitchen · Sat, Oct 10"), "{screen}");
}

#[test]
fn marked_rows_show_in_the_gutter_and_status() {
    let mut app = seeded();
    keys(&mut app, "1ggv");
    let screen = render(&app, 90, 16);
    let line = screen.lines().find(|l| l.contains("Buy milk")).unwrap();
    assert!(line.contains("▌"), "{screen}");
    assert!(screen.contains("1 selected"), "{screen}");
}

#[test]
fn settings_popup_lists_settings_and_values() {
    let mut app = seeded();
    keys(&mut app, ",");
    let screen = render(&app, 90, 24);
    for expected in ["Settings", "Theme", "Follow Omarchy", "Date format", "YYYY-MM-DD", "Deadline notification time", "09:00"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
}

#[test]
fn holiday_question_and_todays_holiday_render() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    app.holidays_at_start();
    let screen = render(&app, 90, 20);
    assert!(screen.contains("Show public holidays?"), "{screen}");
    let config = Config { holidays: Some("IT".into()), ..Config::default() };
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now()).unwrap();
    let today = now().date_naive();
    let result = Ok(vec![(today, "Festa".to_string())]);
    app.handle(AppEvent::HolidaysFetched { country: "IT".into(), year: 2026, result }, now());
    keys(&mut app, "2");
    let screen = render(&app, 90, 20);
    let title = screen.lines().find(|l| l.contains("Today")).unwrap_or_default();
    assert!(title.contains("Festa"), "{screen}");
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

fn project_world() -> App {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "AHome\nPKitchen\nnBuy paint\nnFix tap\nHLater\n");
    keys(&mut app, "1nCall plumber\n");
    app
}

#[test]
fn renders_sidebar_with_areas_and_projects() {
    let app = project_world();
    let screen = render(&app, 90, 24);
    for expected in ["Inbox", "Trash", "Home", "Kitchen"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
    let lines: Vec<&str> = screen.lines().collect();
    let home = lines.iter().position(|l| l.contains("Home")).unwrap();
    assert!(lines[home + 1].contains("Kitchen"), "project listed under its area\n{screen}");
}

#[test]
fn renders_project_view() {
    let mut app = project_world();
    let kitchen = app.tasks().iter().find(|t| t.title == "Kitchen").unwrap().id;
    keys(&mut app, "FKitchen\n");
    assert_eq!(app.place(), crate::domain::sidebar::Place::Project(kitchen));
    let screen = render(&app, 90, 20);
    for expected in ["Kitchen", "Home", "Buy paint", "Fix tap", "Later"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
}

#[test]
fn move_picker_overlay() {
    let mut app = project_world();
    keys(&mut app, "m");
    let screen = render(&app, 90, 24);
    for expected in ["Move to", "Inbox", "Kitchen", "Kitchen › Later", "Area"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
}

#[test]
fn renders_tags_deadline_checklist_meta() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "4nTaxes\nTmoney\n!today\ncnForms\nReceipts\n\n");
    keys(&mut app, "kx");
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), now());
    let screen = render(&app, 100, 14);
    for expected in ["Taxes", "#money", "1/2", "today"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
}

#[test]
fn renders_repeat_and_reminder_meta() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "2nCall mom\nwtoday 18:30\nnStretch\nRevery 2 days\n");
    let screen = render(&app, 100, 14);
    for expected in ["Call mom", "18:30", "Stretch"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
    keys(&mut app, "3");
    let screen = render(&app, 100, 30);
    for expected in ["Repeating", "Every 2 days"] {
        assert!(screen.contains(expected), "missing {expected:?}\n{screen}");
    }
    keys(&mut app, "2R");
    let screen = render(&app, 100, 14);
    assert!(screen.contains("Repeat ›"), "{screen}");
}
