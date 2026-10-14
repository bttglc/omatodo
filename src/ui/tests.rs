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
    keys(&mut app, "1nBuy milk\n2nWrite spec\nnRead\n");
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
    for expected in ["Inbox", "Today", "Upcoming", "Anytime", "Someday", "Logbook", "Trash", "Write spec", "Read", "help"] {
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
    assert!(screen.contains("→ Kitchen · Tomorrow"), "{screen}");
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

/// The foreground color of the first cell of `needle` on screen.
fn fg_of(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<ratatui::style::Color> {
    for y in 0..buffer.area.height {
        let cells: Vec<(u16, String)> = (0..buffer.area.width).map(|x| (x, buffer[(x, y)].symbol().to_string())).collect();
        let row: String = cells.iter().map(|(_, s)| s.as_str()).collect();
        if let Some(at) = row.find(needle) {
            let mut seen = 0;
            for (x, symbol) in &cells {
                if seen == at {
                    return Some(buffer[(*x, y)].fg);
                }
                seen += symbol.len();
            }
        }
    }
    None
}

fn render_buffer(app: &App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| draw(frame, app, &mut UiState::default())).unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn new_row_colors_recognized_parts() {
    use ratatui::style::Color;
    let mut app = project_world();
    keys(&mut app, "Tcalls\n1nBuy tiles +kit #calls tomorrow 9am");
    let buffer = render_buffer(&app, 100, 20);
    assert_eq!(fg_of(&buffer, "Buy tiles"), Some(Color::White));
    assert_eq!(fg_of(&buffer, "+kit"), Some(Color::Blue), "a project in the accent color");
    assert_eq!(fg_of(&buffer, "#calls tomorrow"), Some(Color::Magenta), "a tag in magenta");
    assert_eq!(fg_of(&buffer, "tomorrow 9am"), Some(Color::Green), "the schedule in green");
}

#[test]
fn hint_line_shows_legend_then_meaning() {
    let mut app = project_world();
    keys(&mut app, "1n");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("+project  %area  #tag"), "the legend before anything is typed:\n{screen}");
    keys(&mut app, "Buy tiles ");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("+project  %area  #tag"), "and while nothing is recognized:\n{screen}");
    keys(&mut app, "+k");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("+Kitchen"), "matching names after a marker:\n{screen}");
    keys(&mut app, "itchen tomorrow 9am");
    let screen = render(&app, 100, 20);
    let lines: Vec<&str> = screen.lines().collect();
    let row = lines.iter().position(|l| l.contains("Buy tiles +kitchen tomorrow 9am")).expect("the new row");
    assert!(lines[row + 1].contains("→ Kitchen · Tomorrow at 09:00"), "what it means, under the row:\n{screen}");
    keys(&mut app, " every ");
    assert!(render(&app, 100, 20).contains("weekday · mon,thu"), "repeat forms after every");
}

#[test]
fn quick_entry_shows_colors_and_the_same_line() {
    use ratatui::style::Color;
    let draw = |quick: &crate::capture::Quick| {
        let mut terminal = Terminal::new(TestBackend::new(80, 3)).unwrap();
        terminal.draw(|frame| draw_quick(frame, quick, &Theme::ansi(), now().date_naive())).unwrap();
        terminal.backend().buffer().clone()
    };
    let places = crate::domain::title::Places { projects: vec![(1, "Kitchen".into(), None)], ..Default::default() };
    let mut quick = crate::capture::Quick { places, ..Default::default() };
    let line = |buffer: &ratatui::buffer::Buffer| (0..80).map(|x| buffer[(x, 2)].symbol().to_string()).collect::<String>();
    assert!(line(&draw(&quick)).contains("+project  %area  #tag"));
    for c in "Buy tiles +ki".chars() {
        quick.editor.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert!(line(&draw(&quick)).contains("+Kitchen"));
    for c in "tchen tomorrow".chars() {
        quick.editor.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let buffer = draw(&quick);
    assert!(line(&buffer).contains("Buy tiles → Kitchen · Tomorrow"), "{}", line(&buffer));
    assert_eq!(fg_of(&buffer, "+kitchen"), Some(Color::Blue));
    assert_eq!(fg_of(&buffer, "tomorrow"), Some(Color::Green));
}

#[test]
fn rows_show_the_time_first() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "2nStandup 9:30\nnGym every monday 7am\n");
    let bell = crate::ui::icons::bell(app.config().icons);
    let screen = render(&app, 90, 16);
    let row = screen.lines().find(|l| l.contains("Standup")).unwrap();
    assert!(row.contains("09:30  Standup") && !row.contains(bell), "time first, no bell: {row:?}");
    keys(&mut app, "3");
    let screen = render(&app, 90, 30);
    let rows: Vec<&str> = screen.lines().filter(|l| l.contains("Gym")).collect();
    assert!(rows.iter().all(|row| row.contains("07:00  Gym")), "instances and the template show their time: {rows:?}");
}

#[test]
fn line_says_new_and_asks() {
    let mut app = seeded();
    keys(&mut app, "1nFix fence +Garden work tomorrow");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("new project \"Garden work\" · Tomorrow"), "{screen}");
    keys(&mut app, "\n");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("Create project \"Garden work\"?"), "{screen}");
}

#[test]
fn quick_entry_asks_before_creating() {
    use crate::capture::{Quick, QuickOutcome};
    let store = Store::in_memory().unwrap();
    let mut quick = Quick::default();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    for c in "Fix fence +Garden".chars() {
        quick.handle(key(KeyCode::Char(c)), &store, now()).unwrap();
    }
    assert_eq!(quick.handle(key(KeyCode::Enter), &store, now()).unwrap(), QuickOutcome::Continue);
    assert!(matches!(quick.help(now().date_naive()), crate::domain::title::Help::Question(_)));
    assert!(store.all_tasks().unwrap().is_empty());
    assert_eq!(quick.handle(key(KeyCode::Esc), &store, now()).unwrap(), QuickOutcome::Continue, "Esc goes back to the line");
    assert_eq!(quick.editor.text(), "Fix fence +Garden");
    quick.handle(key(KeyCode::Enter), &store, now()).unwrap();
    quick.paste("s");
    assert!(!matches!(quick.help(now().date_naive()), crate::domain::title::Help::Question(_)), "a paste ends the question");
    for code in [KeyCode::Backspace, KeyCode::Enter] {
        quick.handle(key(code), &store, now()).unwrap();
    }
    let saved = quick.handle(key(KeyCode::Enter), &store, now()).unwrap();
    assert_eq!(saved, QuickOutcome::Saved("Added \u{201c}Fix fence\u{201d} → Garden".to_string()));
    let tasks = store.all_tasks().unwrap();
    let garden = tasks.iter().find(|t| t.title == "Garden").unwrap();
    assert_eq!(tasks.iter().find(|t| t.title == "Fix fence").unwrap().project, Some(garden.id));
}

#[test]
fn question_is_bold() {
    let mut app = seeded();
    keys(&mut app, "1nFix fence +Garden\n");
    let buffer = render_buffer(&app, 100, 20);
    let (x, y) = (0..buffer.area.height)
        .find_map(|y| {
            let row: String = (0..buffer.area.width).map(|x| buffer[(x, y)].symbol().to_string()).collect();
            row.find("Create project").map(|at| (row[..at].chars().count() as u16, y))
        })
        .expect("the question is on screen");
    assert!(buffer[(x, y)].modifier.contains(ratatui::style::Modifier::BOLD), "it stands out without relying on color");
    assert_eq!(buffer[(x, y)].fg, ratatui::style::Color::Yellow, "in the theme's own yellow");
}

fn screen_text(buffer: &ratatui::buffer::Buffer) -> Vec<String> {
    (0..buffer.area.height).map(|y| (0..buffer.area.width).map(|x| buffer[(x, y)].symbol().to_string()).collect()).collect()
}

#[test]
fn overlays_never_cover_the_sidebar() {
    let mut app = project_world();
    keys(&mut app, "1");
    let sidebar = |app: &App| -> Vec<String> {
        screen_text(&render_buffer(app, 121, 34)).iter().take(33).map(|row| row.chars().take(25).collect()).collect()
    };
    let plain = sidebar(&app);
    let esc = |app: &mut App| app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), now());
    for (open, name) in [("?", "help"), ("N", "notes"), ("F", "search"), ("m", "move"), ("#", "tags"), (",", "settings"), ("c", "checklist")] {
        keys(&mut app, open);
        assert_eq!(sidebar(&app), plain, "{name} covers the sidebar");
        esc(&mut app);
        esc(&mut app);
    }
}

#[test]
fn new_row_line_wraps() {
    let mut app = seeded();
    keys(&mut app, "1n");
    let joined = |app: &App| screen_text(&render_buffer(app, 80, 24)).iter().map(|r| r.trim().to_string()).collect::<Vec<_>>().join(" ");
    assert!(joined(&app).contains("\"quotes\" keep text"), "the legend is whole: {}", joined(&app));
    let rows = screen_text(&render_buffer(&app, 80, 24));
    let list_pane = |r: &String| r.split_once('│').map_or(r.clone(), |(_, list)| list.to_string());
    assert!(!rows.iter().any(|r| list_pane(r).trim_start().starts_with('·')), "a wrapped line never starts with a separator:\n{}", rows.join("\n"));
    keys(&mut app, "Fix fence +Garden work %Outdoor tomorrow\n");
    assert!(joined(&app).contains("Create project \"Garden work\" and area \"Outdoor\"?"), "{}", joined(&app));
    assert!(!joined(&app).contains("Enter yes"), "the key bar says the keys");
}

#[test]
fn checklist_hints_only_in_the_key_bar() {
    let mut app = seeded();
    keys(&mut app, "c");
    let rows = screen_text(&render_buffer(&app, 100, 24));
    assert_eq!(rows.iter().filter(|r| r.contains("n add")).count(), 1, "{}", rows.join("\n"));
}

fn key_bar(app: &App) -> String {
    screen_text(&render_buffer(app, 140, 20)).last().cloned().unwrap_or_default()
}

fn esc_key(app: &mut App) {
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), now());
}

#[test]
fn prompts_show_examples_and_the_current_value() {
    let mut app = seeded();
    keys(&mut app, "1nIn the inbox\nw");
    assert!(key_bar(&app).contains("tomorrow · fri 9am · every monday · someday · anytime · now Inbox"), "{}", key_bar(&app));
    esc_key(&mut app);
    // In Today the to-do stays in view while its schedule changes.
    keys(&mut app, "2gnPlain\nw");
    assert!(key_bar(&app).contains("now Today"), "{}", key_bar(&app));
    keys(&mut app, "today 9am\nw");
    assert!(key_bar(&app).contains("now Today at 09:00"), "the current value: {}", key_bar(&app));
    esc_key(&mut app);
    keys(&mut app, "!");
    assert!(key_bar(&app).contains("fri · oct 20 · in 3 days · none removes"), "{}", key_bar(&app));
    keys(&mut app, "oct 20\n!");
    assert!(key_bar(&app).contains("Tue, Oct 20"), "the current deadline is there to edit: {}", key_bar(&app));
    esc_key(&mut app);
    keys(&mut app, "R");
    let bar = key_bar(&app);
    assert!(bar.contains("daily · weekdays · every mon,thu · every 2 weeks · after 3 days") && !bar.contains("stop"), "{bar}");
    keys(&mut app, "every 3 days\nR");
    assert!(key_bar(&app).contains("every 3 days"), "the current rule is there to edit: {}", key_bar(&app));
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)), now());
    assert!(key_bar(&app).contains("now Every 3 days · empty stops"), "cleared, it says what Enter does: {}", key_bar(&app));
    esc_key(&mut app);
    keys(&mut app, "Terrands, shopping\n");
    keys(&mut app, "jT");
    assert!(key_bar(&app).contains("errands · shopping"), "existing tags: {}", key_bar(&app));
}

#[test]
fn prompt_counts_marked_todos() {
    let mut app = seeded();
    keys(&mut app, "1nOne\nnTwo\nkvjvw");
    assert!(key_bar(&app).contains("When (2 to-dos) ›"), "{}", key_bar(&app));
}

#[test]
fn key_bar_follows_place_and_focus() {
    let mut app = project_world();
    keys(&mut app, "1");
    assert!(key_bar(&app).contains("n new · m move · t today · w when · x done · ? help"), "Inbox: {}", key_bar(&app));
    keys(&mut app, "2");
    assert!(key_bar(&app).contains("n new · x done · t today · w when · ? help"), "Today: {}", key_bar(&app));
    keys(&mut app, "6");
    assert!(key_bar(&app).contains("x reopen · d trash · L log now · ? help"), "Logbook: {}", key_bar(&app));
    keys(&mut app, "7");
    assert!(key_bar(&app).contains("r restore · E empty · ? help"), "Trash: {}", key_bar(&app));
    keys(&mut app, "h");
    assert!(key_bar(&app).contains("Enter open · P project · A area · i rename · d delete · l list"), "sidebar: {}", key_bar(&app));
    keys(&mut app, "G\n");
    assert!(key_bar(&app).contains("n new · H heading · x done · w when · m move · ? help"), "project: {}", key_bar(&app));
    keys(&mut app, "hk\n");
    assert!(key_bar(&app).contains("n new · P project · x done · m move · ? help"), "area: {}", key_bar(&app));
}

#[test]
fn no_match_says_so() {
    let mut app = seeded();
    keys(&mut app, "Fzzzz");
    let screen = screen_text(&render_buffer(&app, 121, 34)).join("\n");
    assert!(screen.contains("Nothing matches \"zzzz\" (the Trash isn't searched)"), "{screen}");
    esc_key(&mut app);
    keys(&mut app, "mzzzz");
    let screen = screen_text(&render_buffer(&app, 121, 34)).join("\n");
    assert!(screen.contains("Nothing matches \"zzzz\"") && !screen.contains("Trash isn't"), "{screen}");
}

#[test]
fn quick_entry_says_its_keys() {
    let draw = |quick: &crate::capture::Quick| {
        let mut terminal = Terminal::new(TestBackend::new(98, 5)).unwrap();
        terminal.draw(|frame| draw_quick(frame, quick, &Theme::ansi(), now().date_naive())).unwrap();
        screen_text(terminal.backend().buffer()).last().cloned().unwrap()
    };
    let mut quick = crate::capture::Quick::default();
    assert!(draw(&quick).contains("Enter adds · Esc closes"), "{}", draw(&quick));
    quick.asking = true;
    assert!(draw(&quick).contains("Enter creates · Esc back to the line"), "{}", draw(&quick));
}

#[test]
fn picker_labels_name_path_and_kind() {
    let mut app = project_world();
    keys(&mut app, "1m");
    let screen = screen_text(&render_buffer(&app, 121, 34)).join("\n");
    assert!(screen.contains("Home › Kitchen  Project") && screen.contains("Kitchen › Later  Heading") && screen.contains("Home  Area"), "{screen}");
    esc_key(&mut app);
    keys(&mut app, "Fkitchen");
    let screen = screen_text(&render_buffer(&app, 121, 34)).join("\n");
    assert!(screen.contains("Kitchen  Project · Home") && !screen.contains("Kitchen  Kitchen"), "{screen}");
}

#[test]
fn update_notice_shows_in_the_key_bar() {
    let mut app = seeded();
    assert!(!key_bar(&app).contains("updated"));
    app.set_updated();
    assert!(key_bar(&app).contains("omatodo was updated · quit (q) and reopen to use it"), "{}", key_bar(&app));
}

#[test]
fn tags_prompt_lists_tags_matching_the_word() {
    let mut app = seeded();
    keys(&mut app, "1nTagged\nTerrands, shopping, work\nnPlain\nT");
    assert!(key_bar(&app).contains("errands · shopping · work"), "nothing typed: all of them: {}", key_bar(&app));
    keys(&mut app, "sh");
    let bar = key_bar(&app);
    assert!(bar.contains("shopping") && !bar.contains("errands") && !bar.contains("work"), "{bar}");
    keys(&mut app, "opping, ");
    let bar = key_bar(&app);
    assert!(bar.contains("errands · work") && !bar.contains("· shopping"), "a new word: the ones not typed yet: {bar}");
}

#[test]
fn matched_letters_are_highlighted() {
    let mut app = seeded();
    keys(&mut app, "1nCall the bank about fees\nFbnkfee");
    let buffer = render_buffer(&app, 121, 34);
    let rows = screen_text(&buffer);
    let y = rows.iter().position(|r| r.contains("│ Call the bank about fees")).expect("the result row in the search box");
    let x = rows[y].chars().collect::<Vec<_>>();
    let at = |needle: &str| x.windows(needle.chars().count()).position(|w| w.iter().collect::<String>() == needle).unwrap() as u16;
    let bank = at("bank");
    assert_eq!(buffer[(bank, y as u16)].fg, ratatui::style::Color::Blue, "the matched b is in the accent color");
    assert_eq!(buffer[(bank + 2, y as u16)].fg, ratatui::style::Color::Blue, "and the n");
    assert_ne!(buffer[(bank + 1, y as u16)].fg, ratatui::style::Color::Blue, "the a wasn't typed");
    assert_ne!(buffer[(at("Call"), y as u16)].fg, ratatui::style::Color::Blue, "an unmatched letter is not");
}

#[test]
fn finder_rows_say_where_and_when() {
    let mut app = project_world();
    keys(&mut app, "1nDentist tomorrow 3pm\nnBuy tiles +Kitchen by fri\nTerrands\nF");
    let screen = screen_text(&render_buffer(&app, 121, 34)).join("\n");
    for expected in ["Today  List", "Kitchen  Project · Home", "Home  Area", "#errands  Tag", "Dentist  Upcoming · Tomorrow at 15:00", "Buy tiles  Kitchen · due Fri, Oct 16"] {
        assert!(screen.contains(expected), "missing {expected:?}:\n{screen}");
    }
}

#[test]
fn keys_list_shows_every_key() {
    let down = |app: &mut App| app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)), now());
    for (w, h) in [(121u16, 34u16), (80, 24)] {
        let mut app = seeded();
        keys(&mut app, "?");
        let mut seen = String::new();
        for _ in 0..crate::keymap::KEYS.len() + 2 {
            seen.push_str(&screen_text(&render_buffer(&app, w, h)).join("\n"));
            down(&mut app);
        }
        assert!(seen.contains("Keys") && !seen.contains("Mouse"), "{w}x{h}");
        for row in crate::keymap::KEYS {
            let first_word = row.what.split_whitespace().next().unwrap();
            assert!(seen.contains(first_word), "{w}x{h}: {:?} never shown", row.what);
            if w == 121 {
                assert!(seen.contains(row.what), "121x34: {:?} shown whole", row.what);
            }
        }
    }
}

#[test]
fn key_hints_can_be_turned_off() {
    let mut app = project_world();
    keys(&mut app, "1,");
    assert!(render(&app, 121, 34).contains("Key hints at the bottom"), "a row in settings");
    keys(&mut app, "jjjjl");
    assert!(!app.config().key_hints, "l turns it off");
    esc_key(&mut app);
    assert_eq!(key_bar(&app).trim(), "", "nothing happening: an empty line");
    keys(&mut app, "w");
    assert!(key_bar(&app).contains("When ›"), "prompts still show: {}", key_bar(&app));
    esc_key(&mut app);
    keys(&mut app, "v");
    assert!(key_bar(&app).contains("1 selected"), "marks still show: {}", key_bar(&app));
    esc_key(&mut app);
    keys(&mut app, "u");
    assert!(key_bar(&app).contains("Undone: added"), "messages still show: {}", key_bar(&app));
    keys(&mut app, "nTyping");
    assert!(key_bar(&app).contains("Enter save"), "the keys of what you're typing stay: {}", key_bar(&app));
}

#[test]
fn finder_says_what_it_finds() {
    let mut app = project_world();
    keys(&mut app, "F");
    assert!(render(&app, 121, 34).contains("╭ Find "), "{}", render(&app, 121, 34));
    assert!(key_bar(&app).contains("FIND  type to find anything · ↑↓ choose · Enter go · Esc cancel"), "{}", key_bar(&app));
    keys(&mut app, "zzqx");
    assert!(render(&app, 121, 34).contains("(the Trash isn't searched)"));
}

#[test]
fn pickers_keep_emoji_and_accents_whole() {
    let mut app = project_world();
    keys(&mut app, "1n🇮🇹 Trip\nn👍🏽 Thanks Rene\u{301}\n2F");
    let symbols = |app: &App| render_buffer(app, 121, 34).content.iter().map(|c| c.symbol().to_string()).collect::<Vec<_>>();
    for whole in ["🇮🇹", "👍🏽", "e\u{301}"] {
        assert!(symbols(&app).iter().any(|s| s == whole), "{whole} drawn in one cell, with nothing typed");
    }
    keys(&mut app, "ren");
    assert!(symbols(&app).iter().any(|s| s == "e\u{301}"), "and with its letter lit");
}

#[test]
fn a_cut_label_never_lights_its_ellipsis() {
    let mut app = project_world();
    let long = "a".repeat(80);
    keys(&mut app, &format!("1n{long}\n2F{long}"));
    let buffer = render_buffer(&app, 70, 20);
    let ellipses: Vec<_> = buffer.content.iter().filter(|c| c.symbol() == "…").collect();
    assert!(!ellipses.is_empty(), "the label is cut");
    assert!(ellipses.iter().all(|c| !c.modifier.contains(ratatui::style::Modifier::BOLD)), "… is not a matched letter");
}

#[test]
fn a_hint_that_fills_the_row_never_panics() {
    let mut app = project_world();
    let long = "Renovation of the whole house before the family arrives for the holidays";
    keys(&mut app, &format!("P{long}\n"));
    keys(&mut app, "nTiles\n2F");
    for width in [24, 30, 40, 50] {
        render(&app, width, 12);
    }
    keys(&mut app, "tiles");
    for width in [24, 30, 40, 50] {
        render(&app, width, 12);
    }
}

#[test]
fn key_hints_drop_whole_parts_when_narrow() {
    let bar = |app: &App, width: u16| screen_text(&render_buffer(app, width, 20)).last().cloned().unwrap_or_default().trim_end().to_string();
    let mut app = project_world();
    keys(&mut app, "1F");
    assert!(bar(&app, 80).ends_with("Esc cancel"), "fits at 80: {}", bar(&app, 80));
    let full = "type to find anything · ↑↓ choose · Enter go · Esc cancel";
    let whole: Vec<String> = (1..=4).map(|n| full.split(" · ").take(n).collect::<Vec<_>>().join(" · ")).collect();
    for width in [30, 40, 50, 60] {
        let shown = bar(&app, width);
        assert!(whole.iter().any(|w| shown.ends_with(w.as_str())), "{width} columns: whole parts only, got {shown:?}");
    }
    esc_key(&mut app);
    keys(&mut app, "nNew");
    for width in [30, 40, 50] {
        let shown = bar(&app, width);
        assert!(shown.ends_with("Enter save") || shown.ends_with("Esc cancel"), "{width} columns: {shown:?}");
    }
}

#[test]
fn today_is_one_list() {
    let mut app = project_world();
    keys(&mut app, "2nRead tonight\nnCall mom\nkkeje");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("Read") && screen.contains("Call mom"), "{screen}");
    assert!(!screen.contains("Evening"), "no This Evening section, and e does nothing: {screen}");
}

// ----- Settings › Sync -----

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            c => KeyCode::Char(c),
        };
        app.handle(AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)), now());
    }
}

/// An app with somewhere to keep its sync key, at the Sync row of Settings.
fn at_sync_row(app: &mut App, data: &std::path::Path) {
    app.set_sync_context(data.to_path_buf(), "machine".into());
    typed(app, ",");
    for _ in 0..crate::app::settings::rows(app.config()).len() {
        typed(app, "j");
    }
}

#[test]
fn sync_row_opens_the_pop_up() {
    let data = tempfile::tempdir().unwrap();
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    assert!(render(&app, 121, 34).contains("Sync"), "a Sync row in Settings");
    typed(&mut app, "\n");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("Sync folder") && screen.contains("Off"), "{screen}");
}

#[test]
fn turning_sync_on_in_an_empty_folder() {
    let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    typed(&mut app, "\n\n");
    assert!(key_bar(&app).contains("Sync folder"), "{}", key_bar(&app));
    typed(&mut app, &format!("{}\n", folder.path().display()));
    assert!(key_bar(&app).contains("Passphrase"), "{}", key_bar(&app));
    typed(&mut app, "correct horse\ncorrect horse\n");
    assert!(key_bar(&app).contains("name"), "{}", key_bar(&app));
    for _ in 0..40 {
        app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)), now());
    }
    typed(&mut app, "laptop\n");
    assert!(folder.path().join("omatodo-sync").join("key.age").exists(), "sync is on");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("laptop"), "this device in the list: {screen}");
}

#[test]
fn a_short_passphrase_is_refused_when_starting() {
    let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    typed(&mut app, &format!("\n\n{}\nshort\n", folder.path().display()));
    assert!(key_bar(&app).contains("Passphrase") && !key_bar(&app).contains("again"), "{}", key_bar(&app));
    assert!(app.status().is_some_and(|s| s.contains("10 characters")), "{:?}", app.status());
}

#[test]
fn a_new_passphrase_is_typed_twice() {
    let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    typed(&mut app, &format!("\n\n{}\ncorrect horse\ncorrect horse\nlaptop\n", folder.path().display()));
    let locked = std::fs::read(folder.path().join("omatodo-sync/key.age")).unwrap();
    typed(&mut app, "jj\n");
    assert!(key_bar(&app).contains("New passphrase"), "{}", key_bar(&app));
    typed(&mut app, "a new passphrase\n");
    assert!(key_bar(&app).contains("again"), "asked again: {}", key_bar(&app));
    typed(&mut app, "a new passphrasf\n");
    assert!(app.status().is_some_and(|s| s.contains("differ")), "{:?}", app.status());
    assert_eq!(std::fs::read(folder.path().join("omatodo-sync/key.age")).unwrap(), locked, "nothing changed yet");
    typed(&mut app, "a new passphrase\na new passphrase\n");
    assert!(app.status().is_some_and(|s| s.contains("Passphrase changed")), "{:?}", app.status());
}

#[test]
fn passphrase_is_never_shown() {
    let (data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    typed(&mut app, &format!("\n\n{}\nhunter2", folder.path().display()));
    let screen = render(&app, 121, 34);
    assert!(!screen.contains("hunter2"), "{screen}");
    assert!(screen.contains("•••••••"), "dots instead: {screen}");
}

/// Laptop (this app) and a phone sharing `folder`.
fn laptop_and_phone(folder: &std::path::Path, data: &std::path::Path, phone_data: &std::path::Path) -> (App, Store) {
    use crate::sync::setup::{Here, Joined};
    let laptop = Store::in_memory().unwrap();
    laptop.insert(crate::store::NewTask { title: "Call mom".into(), now: 1, ..Default::default() }).unwrap();
    let engine = Here::new(&laptop, data, "machine").start(folder, "correct horse battery", "laptop", now().timestamp_millis()).unwrap();
    let phone = Store::in_memory().unwrap();
    let Joined::Ready(mut phone_engine) = Here::new(&phone, phone_data, "phone").join(folder, "correct horse battery", "phone", now().timestamp_millis()).unwrap() else {
        panic!()
    };
    phone_engine.sync_once(&phone, now().timestamp_millis()).unwrap();
    let mut app = App::new(laptop, Config::default(), Theme::ansi(), now()).unwrap();
    app.set_sync_context(data.to_path_buf(), "machine".into());
    app.set_sync(Some(engine));
    (app, phone)
}

#[test]
fn device_list_shows_last_sync_and_backlog() {
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, _phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    at_sync_row(&mut app, data.path());
    typed(&mut app, "\n");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("laptop") && screen.contains("phone"), "{screen}");
    assert!(screen.contains("synced"), "when the phone last synced: {screen}");
}

#[test]
fn removing_a_device_asks_first() {
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, _phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    at_sync_row(&mut app, data.path());
    typed(&mut app, "\njjd");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("Remove phone"), "asks first: {screen}");
    typed(&mut app, "y");
    let marks = std::fs::read_dir(folder.path().join("omatodo-sync/devices")).unwrap().flatten().filter(|d| d.path().join("removed").exists()).count();
    assert_eq!(marks, 1, "removed everywhere");
}

#[test]
fn join_question_offers_three_choices() {
    use crate::sync::setup::Here;
    let (data, laptop_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let laptop = Store::in_memory().unwrap();
    laptop.insert(crate::store::NewTask { title: "Shared one".into(), now: 1, ..Default::default() }).unwrap();
    Here::new(&laptop, laptop_data.path(), "laptop").start(folder.path(), "correct horse battery", "laptop", now().timestamp_millis()).unwrap();
    let mut app = project_world();
    at_sync_row(&mut app, data.path());
    typed(&mut app, &format!("\n\n{}\ncorrect horse battery\n", folder.path().display()));
    for _ in 0..40 {
        app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)), now());
    }
    typed(&mut app, "phone\n");
    let screen = render(&app, 121, 34);
    for choice in ["Merge both", "Use the shared list", "Keep this computer"] {
        assert!(screen.contains(choice), "{choice}: {screen}");
    }
    typed(&mut app, "m");
    keys(&mut app, "1");
    assert!(app.world().tasks.iter().any(|t| t.title == "Shared one"), "merged");
    assert!(app.world().tasks.iter().any(|t| t.title == "Call plumber"), "nothing of this computer's lost");
}

#[test]
fn return_question_names_the_device() {
    use crate::sync::setup::Here;
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    let phone_here = Here::new(&phone, phone_data.path(), "phone");
    let mut phone_engine = phone_here.open().unwrap().unwrap();
    let laptop_id = app.store_for_sync().sync_state("device").unwrap().unwrap();
    phone_here.remove(&phone_engine, &laptop_id, now().timestamp_millis()).unwrap();
    phone_engine.sync_once(&phone, now().timestamp_millis()).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(1));
    let screen = render(&app, 121, 34);
    assert!(screen.contains("removed") && screen.contains("phone"), "says who removed it: {screen}");
    assert!(screen.contains("Get up to date") && screen.contains("Merge"), "{screen}");
}

#[test]
fn brake_question_says_how_many() {
    use crate::sync::setup::Here;
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    let phone_here = Here::new(&phone, phone_data.path(), "phone");
    let mut phone_engine = phone_here.open().unwrap().unwrap();
    let ids: Vec<i64> = (0..60).map(|n| phone.insert(crate::store::NewTask { title: format!("Item {n}"), now: 2, ..Default::default() }).unwrap()).collect();
    phone_engine.sync_once(&phone, now().timestamp_millis()).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(1));
    for id in ids {
        phone.set_trashed(id, true, 3).unwrap();
    }
    phone.empty_trash().unwrap();
    phone_engine.sync_once(&phone, now().timestamp_millis() + 2000).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(3));
    let screen = render(&app, 121, 34);
    assert!(screen.contains("phone") && screen.contains("60"), "{screen}");
    typed(&mut app, "a");
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(4));
    assert!(!app.world().tasks.iter().any(|t| t.title.starts_with("Item")), "applied once agreed");
}

#[test]
fn a_failing_sync_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, _phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    let devices = folder.path().join("omatodo-sync/devices");
    std::fs::set_permissions(&devices, std::fs::Permissions::from_mode(0o000)).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(1));
    std::fs::set_permissions(&devices, std::fs::Permissions::from_mode(0o755)).unwrap();
    let problem = app.sync_problem().unwrap_or_default();
    assert!(problem.contains("Sync failed"), "the window says so: {problem:?}");
}

#[test]
fn a_dismissed_question_stays_visible() {
    use crate::sync::setup::Here;
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    let mut phone_engine = Here::new(&phone, phone_data.path(), "phone").open().unwrap().unwrap();
    let ids: Vec<i64> = (0..60).map(|n| phone.insert(crate::store::NewTask { title: format!("Item {n}"), now: 2, ..Default::default() }).unwrap()).collect();
    phone_engine.sync_once(&phone, now().timestamp_millis()).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(1));
    for id in ids {
        phone.set_trashed(id, true, 3).unwrap();
    }
    phone.empty_trash().unwrap();
    phone_engine.sync_once(&phone, now().timestamp_millis() + 2000).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(3));
    typed(&mut app, "n");
    assert!(app.sync_problem().unwrap_or_default().contains("paused"), "{:?}", app.sync_problem());
    at_sync_row(&mut app, data.path());
    typed(&mut app, "\nr");
    assert!(render(&app, 121, 34).contains("would remove 60"), "r brings the question back");
}

#[test]
fn the_keys_list_shows_whole_lines_in_a_usual_small_terminal() {
    let mut app = seeded();
    keys(&mut app, "?");
    let screen = render(&app, 80, 24);
    for line in ["When… (fri 9am, every mon 7am)", "Repeat… (daily, every mon,thu)"] {
        assert!(screen.contains(line), "{line}: {screen}");
    }
}

#[test]
fn a_new_key_is_asked_twice_and_shuts_out_the_old_one() {
    use crate::sync::engine::{Pause, ReturnReason};
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    at_sync_row(&mut app, data.path());
    typed(&mut app, "\n");
    assert!(render(&app, 121, 34).contains("New key"), "{}", render(&app, 121, 34));
    typed(&mut app, "jjjj\n");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("lost"), "says what it is for, and asks first: {screen}");
    typed(&mut app, "y");
    typed(&mut app, "a brand new passphrase\na brand new passphrase\n");
    assert!(app.status().is_some_and(|s| s.contains("new passphrase")), "{:?}", app.status());
    // The phone still has the old key: it stops and asks.
    let mut phone_engine = crate::sync::setup::Here::new(&phone, phone_data.path(), "phone").open().unwrap().unwrap();
    let report = phone_engine.sync_once(&phone, now().timestamp_millis() + 5000).unwrap();
    assert_eq!(report.paused, Some(Pause::Returning(ReturnReason::NewKey)));
}

#[test]
fn after_a_new_key_elsewhere_this_device_asks_for_the_new_passphrase() {
    let (data, phone_data, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, phone) = laptop_and_phone(folder.path(), data.path(), phone_data.path());
    phone.insert(crate::store::NewTask { title: "From the phone".into(), now: 2, ..Default::default() }).unwrap();
    let here = crate::sync::setup::Here::new(&phone, phone_data.path(), "phone");
    let phone_engine = here.open().unwrap().unwrap();
    here.new_key(phone_engine, "a brand new passphrase", now().timestamp_millis() + 1000).unwrap();
    app.handle(AppEvent::SyncFolderChanged, now());
    app.handle(AppEvent::Tick, now() + chrono::Duration::seconds(2));
    let screen = render(&app, 121, 34);
    assert!(screen.contains("changed this folder's key"), "{screen}");
    typed(&mut app, "p");
    typed(&mut app, "correct horse battery\n");
    assert!(app.status().is_some_and(|s| s.contains("doesn't unlock")), "{:?}", app.status());
    typed(&mut app, "a brand new passphrase\n");
    assert_eq!(app.status(), Some("Sync is on"));
    assert!(app.tasks().iter().any(|t| t.title == "From the phone"), "back in, with what the phone had");
}

#[test]
fn theme_row_says_which_is_showing() {
    let mut config = crate::config::Config::default();
    config.theme = crate::config::ThemeChoice::System;
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now()).unwrap();
    typed(&mut app, ",");
    let screen = render(&app, 121, 34);
    assert!(screen.contains("By the system · dark"), "{screen}");
    assert!(screen.contains("Light theme") && screen.contains("Dark theme"), "{screen}");
}

#[test]
fn an_empty_project_says_which_key_adds() {
    let mut app = seeded();
    keys(&mut app, "PGarden\n");
    let screen = render(&app, 100, 20);
    assert!(screen.contains("No to-dos yet — press n to add one"), "the terminal names its key:\n{screen}");
}

fn quick_row(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
    (0..buffer.area.width).map(|x| buffer[(x, y)].symbol().to_string()).collect::<String>().trim().to_string()
}

fn type_quick(quick: &mut crate::capture::Quick, text: &str) {
    for c in text.chars() {
        quick.editor.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn joined(pieces: &[Piece]) -> String {
    pieces.iter().map(|p| p.text.as_str()).collect()
}

#[test]
fn card_matches_the_terminal_window() {
    use ratatui::style::Color;
    let theme = Theme { accent: Color::Rgb(1, 2, 3), green: Color::Rgb(4, 5, 6), bright: Color::Rgb(7, 8, 9), ..Theme::ansi() };
    let places = crate::domain::title::Places { projects: vec![(1, "Kitchen".into(), None)], ..Default::default() };
    let mut quick = crate::capture::Quick { places, ..Default::default() };
    type_quick(&mut quick, "Buy tiles +Kitchen tomorrow");
    let today = now().date_naive();
    let card = card(&quick, &theme, today, 77);
    assert_eq!(card.title, "New to-do");
    assert_eq!(card.text, "Buy tiles +Kitchen tomorrow");
    assert_eq!(card.cursor, 27);
    assert_eq!(joined(&card.pieces), card.text);
    let color_of = |text: &str| card.pieces.iter().find(|p| p.text.contains(text)).and_then(|p| p.color.clone());
    assert_eq!(color_of("+Kitchen").as_deref(), Some("#010203"));
    assert_eq!(color_of("tomorrow").as_deref(), Some("#040506"));
    assert_eq!(color_of("Buy tiles").as_deref(), Some("#070809"));
    assert_eq!(card.keys, "Enter adds · Esc closes");
    assert_eq!(card.done, None);

    let mut terminal = Terminal::new(TestBackend::new(80, 4)).unwrap();
    terminal.draw(|frame| draw_quick(frame, &quick, &theme, today)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    assert_eq!(joined(&card.lines[0]), quick_row(&buffer, 2));
    assert_eq!(card.keys, quick_row(&buffer, 3));
}

#[test]
fn card_asks_before_creating() {
    let store = Store::in_memory().unwrap();
    let mut quick = crate::capture::Quick::default();
    type_quick(&mut quick, "Call +Garden");
    quick.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &store, now()).unwrap();
    let card = card(&quick, &Theme::ansi(), now().date_naive(), 60);
    assert_eq!(card.keys, "Enter creates · Esc back to the line");
    assert!(card.lines[0][0].bold);
    assert!(joined(&card.lines[0]).contains("Garden"), "{:?}", card.lines);
    assert_eq!(card.pieces.iter().find(|p| !p.text.is_empty()).and_then(|p| p.color.clone()), None, "ANSI colors have no hex");
}

#[test]
fn a_when_that_is_not_a_date_yet_says_so_and_keeps_the_examples() {
    let mut app = seeded();
    keys(&mut app, "wblorp");
    let screen = render(&app, 120, 20);
    let status = screen.lines().last().unwrap();
    assert!(status.contains("not a date yet"), "{status}");
    assert!(status.contains("fri 9am"), "{status}");
}

#[test]
fn a_short_title_is_never_cut_for_its_details() {
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now()).unwrap();
    keys(&mut app, "1nStandup weekdays 9:30 #work\n\n\x1b3");
    let screen = render(&app, 80, 24);
    let row = screen.lines().find(|l| l.contains("Weekdays") || l.contains("Stan")).unwrap();
    assert!(row.contains("Standup"), "{row}");
}

#[test]
fn a_rejected_date_shows_the_error_whole_instead_of_the_hint() {
    let mut app = seeded();
    keys(&mut app, "wblorp\n");
    let screen = render(&app, 110, 20);
    let status = screen.lines().last().unwrap();
    assert!(status.contains("Unrecognized date: blorp · try tomorrow, fri, oct 20 or in 3 days") || status.contains("Unrecognized date: blorp · try tomorrow, fri 9am or every monday"), "{status}");
    assert!(!status.contains("not a date yet"), "{status}");
}
