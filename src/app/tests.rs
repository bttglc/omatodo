use super::*;
use crate::config::Config;
use crate::domain::rules::LogbookMode;
use crate::domain::sidebar::Place;
use crate::domain::task::{Kind, ListId, Status};
use crate::store::Store;
use crate::theme::Theme;
use crate::domain::task::{Start, Task};
use chrono::{Duration, Local, TimeZone};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn at(day: u32, hour: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 10, day, hour, 0, 0).single().unwrap()
}

fn app_with(mode: LogbookMode, now: DateTime<Local>) -> App {
    let config = Config { logbook: mode, ..Config::default() };
    App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now).unwrap()
}

fn key(app: &mut App, code: KeyCode, now: DateTime<Local>) {
    app.handle(AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)), now);
}

/// Sends each char as a key press; `\n` is Enter, `\x1b` is Esc.
fn keys(app: &mut App, text: &str, now: DateTime<Local>) {
    for c in text.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            c => KeyCode::Char(c),
        };
        key(app, code, now);
    }
}

fn titles(app: &App) -> Vec<String> {
    app.view()
        .rows
        .iter()
        .map(|r| match r {
            Row::Header(title, _) => format!("# {title}"),
            Row::Task(t, _) => t.title.clone(),
            Row::Empty(msg) => format!("({msg})"),
            Row::Info(text) => format!("· {text}"),
        })
        .collect()
}

fn task_titles(app: &App) -> Vec<String> {
    app.view().rows.iter().filter_map(|r| match r { Row::Task(t, _) => Some(t.title.clone()), _ => None }).collect()
}

fn find(app: &App, title: &str) -> Task {
    app.tasks().iter().find(|t| t.title == title).cloned().unwrap()
}

#[test]
fn create_in_today_then_complete_daily_stays_until_midnight() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nPay rent\n", now);
    assert_eq!(app.place(), Place::List(ListId::Today));
    assert_eq!(task_titles(&app), ["Pay rent"]);
    assert_eq!(app.selected_task().unwrap().title, "Pay rent");
    keys(&mut app, "x", now);
    assert_eq!(find(&app, "Pay rent").status, Status::Completed);
    assert_eq!(task_titles(&app), ["Pay rent"], "completed item stays until the day ends");
    let tomorrow = at(10, 8);
    app.handle(AppEvent::Tick, tomorrow);
    assert_eq!(task_titles(&app), Vec::<String>::new());
    keys(&mut app, "6", tomorrow);
    assert_eq!(task_titles(&app), ["Pay rent"]);
}

#[test]
fn schedule_tomorrow_moves_to_upcoming_then_promotes_next_day() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nCall bank\n", now);
    keys(&mut app, "wtomorrow\n", now);
    assert_eq!(task_titles(&app), Vec::<String>::new(), "left the Inbox");
    keys(&mut app, "3", now);
    assert_eq!(titles(&app)[0..2], ["# Tomorrow", "Call bank"]);
    let next_day = at(10, 7);
    app.handle(AppEvent::Tick, next_day);
    keys(&mut app, "2", next_day);
    assert_eq!(task_titles(&app), ["Call bank"]);
}

#[test]
fn day_change_promotes_and_advances_log_cutoff() {
    let now = at(9, 23);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nWrap up\n", now);
    keys(&mut app, "x", now);
    keys(&mut app, "1nLater thing\n", now);
    keys(&mut app, "w+1\n", now);
    keys(&mut app, "2", now);
    assert_eq!(task_titles(&app), ["Wrap up"]);
    let after_midnight = now + Duration::hours(2);
    app.handle(AppEvent::Tick, after_midnight);
    assert_eq!(task_titles(&app), ["Later thing"]);
}

#[test]
fn cursor_clamps_when_task_leaves_list() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Immediately, now);
    keys(&mut app, "1nA\nnB\nnC\n", now);
    assert_eq!(task_titles(&app), ["A", "B", "C"]);
    keys(&mut app, "G", now);
    assert_eq!(app.selected_task().unwrap().title, "C");
    keys(&mut app, "x", now);
    assert_eq!(task_titles(&app), ["A", "B"]);
    assert_eq!(app.selected_task().unwrap().title, "B");
    keys(&mut app, "kx", now);
    keys(&mut app, "x", now);
    assert_eq!(task_titles(&app), Vec::<String>::new());
    assert!(app.selected_task().is_none());
    assert_eq!(titles(&app), ["(Inbox is empty)"]);
    keys(&mut app, "jkGgx", now);
}

#[test]
fn someday_and_anytime_keys() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nIdea\n", now);
    keys(&mut app, "s", now);
    keys(&mut app, "5", now);
    assert_eq!(task_titles(&app), ["Idea"]);
    keys(&mut app, "a", now);
    keys(&mut app, "4", now);
    assert_eq!(task_titles(&app), ["Idea"]);
    keys(&mut app, "t", now);
    keys(&mut app, "2", now);
    assert_eq!(titles(&app), ["Idea"]);
    keys(&mut app, "I", now);
    keys(&mut app, "1", now);
    assert_eq!(task_titles(&app), ["Idea"]);
}

#[test]
fn reorder_with_j_k_in_today_uses_today_index() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nA\nnB\nnC\n", now);
    assert_eq!(task_titles(&app), ["A", "B", "C"]);
    keys(&mut app, "K", now);
    assert_eq!(task_titles(&app), ["A", "C", "B"]);
    assert_eq!(app.selected_task().unwrap().title, "C");
    keys(&mut app, "ggJ", now);
    assert_eq!(task_titles(&app), ["C", "A", "B"]);
    assert_eq!(find(&app, "A").index, 0, "Inbox index untouched");
}

#[test]
fn new_task_above_and_below_cursor() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnC\nkoB\nggO0\n", now);
    assert_eq!(task_titles(&app), ["0", "A", "B", "C"]);
}

#[test]
fn trash_restore_and_empty_with_confirm() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nJunk\nnKeep\n", now);
    keys(&mut app, "ggd", now);
    assert_eq!(task_titles(&app), ["Keep"]);
    keys(&mut app, "7", now);
    assert_eq!(task_titles(&app), ["Junk"]);
    keys(&mut app, "r", now);
    assert_eq!(task_titles(&app), Vec::<String>::new());
    keys(&mut app, "1ggd7E", now);
    assert!(matches!(app.mode(), Mode::Confirm(_)));
    keys(&mut app, "n", now);
    assert_eq!(task_titles(&app), ["Junk"], "anything but y cancels");
    keys(&mut app, "Ey", now);
    assert_eq!(task_titles(&app), Vec::<String>::new());
    assert_eq!(app.tasks().len(), 1);
}

#[test]
fn filter_narrows_rows() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nnCall mom\nnBuy bread\n", now);
    keys(&mut app, "/buy", now);
    assert_eq!(task_titles(&app), ["Buy milk", "Buy bread"]);
    keys(&mut app, "\n", now);
    assert_eq!(app.filter(), "buy");
    keys(&mut app, "/zzz\n", now);
    assert_eq!(titles(&app), ["(No matches)"]);
    keys(&mut app, "\x1b", now);
    assert_eq!(task_titles(&app).len(), 3);
}

#[test]
fn cannot_create_in_logbook() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "6n", now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert!(app.status().unwrap().contains("Logbook"));
}

#[test]
fn log_now_in_manual_mode() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Manual, now);
    keys(&mut app, "2nRead\n", now);
    keys(&mut app, "x", now);
    let later = at(12, 9);
    app.handle(AppEvent::Tick, later);
    assert_eq!(task_titles(&app), ["Read"], "manual mode keeps completed items");
    keys(&mut app, "L", later);
    assert_eq!(task_titles(&app), Vec::<String>::new());
    keys(&mut app, "6", later);
    assert_eq!(task_titles(&app), ["Read"]);
}

#[test]
fn when_prompt_parses_and_applies() {
    let now = at(9, 10); // Friday
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nReview\n", now);
    keys(&mut app, "wblurp\n", now);
    assert!(matches!(app.mode(), Mode::When(..)), "bad input keeps the prompt open");
    assert!(app.status().unwrap().contains("Unrecognized"));
    key(&mut app, KeyCode::Esc, now);
    keys(&mut app, "wfri\n", now);
    let t = find(&app, "Review");
    assert_eq!(t.start_date, Some(crate::domain::day::from_text("2026-10-16").unwrap()));
}

#[test]
fn edit_title_and_notes() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nDraft\n", now);
    keys(&mut app, "i v2\n", now);
    assert_eq!(task_titles(&app), ["Draft v2"]);
    keys(&mut app, "Nline one", now);
    key(&mut app, KeyCode::Enter, now);
    keys(&mut app, "two", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    assert_eq!(find(&app, "Draft v2").notes, "line one\ntwo");
    keys(&mut app, "i\x1b", now);
    assert!(matches!(app.mode(), Mode::Normal));
}

#[test]
fn sidebar_navigation_switches_lists() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    assert_eq!(app.place(), Place::List(ListId::Today), "opens on Today");
    keys(&mut app, "hj", now);
    assert_eq!(app.focus(), Focus::Sidebar);
    assert_eq!(app.place(), Place::List(ListId::Upcoming));
    keys(&mut app, "kkk", now);
    assert_eq!(app.place(), Place::List(ListId::Inbox));
    keys(&mut app, "l", now);
    assert_eq!(app.focus(), Focus::List);
    keys(&mut app, "?", now);
    assert!(matches!(app.mode(), Mode::Keys(_)));
    keys(&mut app, "q", now);
    assert!(!app.should_quit() && matches!(app.mode(), Mode::Keys(_)), "q types into the keys list's search");
    keys(&mut app, "\x1b", now);
    keys(&mut app, "q", now);
    assert!(app.should_quit());
}

#[test]
fn counts_show_open_items() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnB\n2nC\nx", now);
    let counts = app.counts();
    assert_eq!(counts.iter().find(|(l, _)| *l == ListId::Inbox).unwrap().1, 2);
    assert_eq!(counts.iter().find(|(l, _)| *l == ListId::Today).unwrap().1, 0);
}

fn find_kind(app: &App, title: &str, kind: Kind) -> Task {
    app.tasks().iter().find(|t| t.title == title && t.kind == kind).cloned().unwrap()
}

/// Moves the cursor onto a section header with the keyboard.
fn select_header(app: &mut App, title: &str, now: DateTime<Local>) {
    let row = app.view().rows.iter().position(|r| matches!(r, Row::Header(t, _) if t == title)).unwrap();
    keys(app, "lg", now);
    while app.selected_row_index() != Some(row) {
        let before = app.selected_row_index();
        keys(app, "j", now);
        assert_ne!(before, app.selected_row_index(), "header {title:?} is not reachable");
    }
}

#[test]
fn enter_opens_project_and_backspace_returns() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n", now);
    let kitchen = find_kind(&app, "Kitchen", Kind::Project);
    assert_eq!(app.place(), Place::Project(kitchen.id), "a new project opens");
    key(&mut app, KeyCode::Backspace, now);
    assert_eq!(app.place(), Place::List(ListId::Today));
    keys(&mut app, "4", now);
    assert_eq!(titles(&app), ["# Kitchen"], "an empty Anytime project still heads its section");
    select_header(&mut app, "Kitchen", now);
    key(&mut app, KeyCode::Enter, now);
    assert_eq!(app.place(), Place::Project(kitchen.id));
}

#[test]
fn new_project_in_area_opens_it() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\n", now);
    let home = app.world().areas[0].id;
    assert_eq!(app.place(), Place::Area(home));
    keys(&mut app, "PGarden\n", now);
    let garden = find_kind(&app, "Garden", Kind::Project);
    assert_eq!(garden.area, Some(home));
    assert_eq!(app.place(), Place::Project(garden.id));
    keys(&mut app, "nWater plants\n", now);
    let todo = find(&app, "Water plants");
    assert_eq!((todo.project, todo.area, todo.start), (Some(garden.id), None, Start::Anytime));
}

#[test]
fn new_todo_in_project_heading_section() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PTrip\nnBook flights\nHPacking\n", now);
    let heading = find_kind(&app, "Packing", Kind::Heading);
    assert_eq!(titles(&app), ["Book flights", "# Packing"]);
    select_header(&mut app, "Packing", now);
    keys(&mut app, "nPassport\n", now);
    let passport = find(&app, "Passport");
    assert_eq!((passport.heading, passport.project), (Some(heading.id), heading.project));
    assert_eq!(titles(&app), ["Book flights", "# Packing", "Passport"]);
}

#[test]
fn move_picker_filters_and_moves() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n", now);
    let kitchen = find_kind(&app, "Kitchen", Kind::Project);
    keys(&mut app, "1nBuy paint\n", now);
    keys(&mut app, "mkit", now);
    assert!(matches!(app.mode(), Mode::Move(..)));
    key(&mut app, KeyCode::Enter, now);
    let paint = find(&app, "Buy paint");
    assert_eq!((paint.project, paint.start), (Some(kitchen.id), Start::Anytime));
    assert_eq!(task_titles(&app), Vec::<String>::new(), "left the Inbox");
    assert!(app.status().unwrap().contains("Kitchen"));
}

#[test]
fn complete_project_confirms_children() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Immediately, now);
    keys(&mut app, "AWork\nPReport\nnDraft\nnReview\n", now);
    let report = find_kind(&app, "Report", Kind::Project);
    key(&mut app, KeyCode::Backspace, now);
    let area = app.world().areas[0].id;
    assert_eq!(app.place(), Place::Area(area));
    assert_eq!(task_titles(&app), ["Report"]);
    keys(&mut app, "x", now);
    assert!(matches!(app.mode(), Mode::Confirm(_)));
    assert!(app.status().unwrap().contains("2"));
    keys(&mut app, "y", now);
    for title in ["Report", "Draft", "Review"] {
        assert_eq!(app.tasks().iter().find(|t| t.title == title).unwrap().status, Status::Completed, "{title}");
    }
    assert_eq!(find_kind(&app, "Report", Kind::Project).id, report.id);
}

#[test]
fn sidebar_rename_and_delete_area() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\nnFix tap\n", now);
    let home = app.world().areas[0].id;
    keys(&mut app, "h", now);
    assert_eq!(app.focus(), Focus::Sidebar);
    keys(&mut app, "i", now);
    assert!(matches!(app.mode(), Mode::Prompt(..)));
    keys(&mut app, "\x1b", now);
    key(&mut app, KeyCode::Char('i'), now);
    for _ in 0..4 {
        key(&mut app, KeyCode::Backspace, now);
    }
    keys(&mut app, "House\n", now);
    assert_eq!(app.world().area(home).unwrap().title, "House");
    keys(&mut app, "dy", now);
    assert!(app.world().areas.is_empty());
    assert!(find(&app, "Fix tap").trashed);
    assert_eq!(app.place(), Place::List(ListId::Today), "leaves the deleted area");
}

#[test]
fn heading_rename_and_delete_keeps_todos() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PMove\nHBoxes\n", now);
    select_header(&mut app, "Boxes", now);
    keys(&mut app, "nTape\n", now);
    select_header(&mut app, "Boxes", now);
    keys(&mut app, "i!\n", now);
    assert_eq!(titles(&app), ["# Boxes!", "Tape"]);
    select_header(&mut app, "Boxes!", now);
    keys(&mut app, "d", now);
    assert_eq!(titles(&app), ["Tape"]);
    assert_eq!(find(&app, "Tape").heading, None);
    assert!(app.tasks().iter().all(|t| t.kind != Kind::Heading));
}


#[test]
fn when_action_out_of_today_suppresses_deadline() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "4nRenew passport\n", now);
    keys(&mut app, "!today\n", now);
    keys(&mut app, "2", now);
    assert_eq!(task_titles(&app), ["Renew passport"], "a due deadline brings it into Today");
    keys(&mut app, "a", now);
    assert_eq!(task_titles(&app), Vec::<String>::new(), "moving it to Anytime removes it from Today");
    app.handle(AppEvent::Tick, now + Duration::hours(2));
    assert_eq!(task_titles(&app), Vec::<String>::new(), "and it does not bounce back");
    keys(&mut app, "4", now);
    keys(&mut app, "!tomorrow\n", now);
    app.handle(AppEvent::Tick, at(11, 9));
    keys(&mut app, "2", at(11, 9));
    assert_eq!(task_titles(&app), ["Renew passport"], "a new deadline is honored again");
}

fn tag_names(app: &App, title: &str) -> Vec<String> {
    let id = find(app, title).id;
    app.world().tags_of(id).iter().map(|t| t.title.clone()).collect()
}

#[test]
fn tag_editor_sets_tags() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nTerrand, home\n", now);
    assert_eq!(tag_names(&app, "Buy milk"), ["errand", "home"]);
    keys(&mut app, "T", now);
    assert!(matches!(app.mode(), Mode::Prompt(PromptKind::Tags(_), e) if e.text() == "errand, home"), "prefilled");
    for _ in 0..6 {
        key(&mut app, KeyCode::Backspace, now);
    }
    keys(&mut app, "\n", now);
    assert_eq!(tag_names(&app, "Buy milk"), ["errand"]);
}

#[test]
fn tag_filter_includes_inherited() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PReport\nnDraft\n", now);
    key(&mut app, KeyCode::Backspace, now);
    keys(&mut app, "4", now);
    select_header(&mut app, "Report", now);
    keys(&mut app, "Twork\n", now);
    keys(&mut app, "1nStray\na4", now);
    keys(&mut app, "#work", now);
    assert!(matches!(app.mode(), Mode::TagPick(_)));
    key(&mut app, KeyCode::Enter, now);
    assert_eq!(task_titles(&app), ["Draft"], "Draft inherits the project's tag; Stray has none");
    keys(&mut app, "\x1b", now);
    assert_eq!(task_titles(&app).len(), 2, "Esc clears the tag filter");
}

#[test]
fn checklist_overlay_toggle_add_delete() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nPack\nc", now);
    assert!(matches!(app.mode(), Mode::Checklist(_)));
    keys(&mut app, "nSocks\nShirts\nHat\n\n", now);
    let items = |app: &App| -> Vec<(String, bool)> {
        let id = find(app, "Pack").id;
        app.world().checklist(id).iter().map(|i| (i.title.clone(), i.done)).collect()
    };
    assert_eq!(items(&app), [("Socks".into(), false), ("Shirts".into(), false), ("Hat".into(), false)]);
    keys(&mut app, "kx", now);
    keys(&mut app, "jd", now);
    assert_eq!(items(&app), [("Socks".into(), false), ("Shirts".into(), true)]);
    keys(&mut app, "K", now);
    assert_eq!(items(&app)[0].0, "Shirts", "K moves the item up");
    keys(&mut app, "\x1b", now);
    assert!(matches!(app.mode(), Mode::Normal));
}

#[test]
fn deadline_prompt_sets_and_clears() {
    let now = at(10, 10); // Saturday
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nTaxes\n!fri\n", now);
    assert_eq!(find(&app, "Taxes").deadline, Some(crate::domain::day::from_text("2026-10-16").unwrap()));
    keys(&mut app, "!someday\n", now);
    assert!(matches!(app.mode(), Mode::Deadline(..)), "a deadline needs a date");
    key(&mut app, KeyCode::Esc, now);
    keys(&mut app, "!", now);
    for _ in 0..10 {
        key(&mut app, KeyCode::Backspace, now);
    }
    keys(&mut app, "\n", now);
    assert_eq!(find(&app, "Taxes").deadline, None);
}

#[test]
fn repeat_prompt_sets_rule() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nWater plants\nRevery 2 days\n", now);
    let instance = find(&app, "Water plants");
    let template = instance.repeat_template.expect("now repeating");
    assert!(app.status().unwrap().contains("Every 2 days"));
    keys(&mut app, "3", now);
    assert!(titles(&app).contains(&"# Repeating".to_string()), "{:?}", titles(&app));
    keys(&mut app, "2", now);
    keys(&mut app, "Rsometimes\n", now);
    assert!(matches!(app.mode(), Mode::Repeat(..)), "bad rule keeps the prompt open");
    key(&mut app, KeyCode::Esc, now);
    keys(&mut app, "R", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)), now);
    keys(&mut app, "none\n", now);
    assert!(app.tasks().iter().all(|t| t.id != template), "stopped");
}

#[test]
fn repeat_instances_appear_when_due() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nStretch\nRdaily\nx", now);
    let tomorrow = at(11, 8);
    app.handle(AppEvent::Tick, tomorrow);
    assert_eq!(task_titles(&app), ["Stretch"], "a new instance lands in Today");
    let shown = app.view().rows.iter().find_map(|r| match r { Row::Task(t, _) => Some(t.clone()), _ => None }).unwrap();
    assert_eq!(shown.status, Status::Open);
}

#[test]
fn completing_after_completion_instance_schedules_next() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nHaircut\nRafter 3 weeks\nx", now);
    let open: Vec<Task> = app.tasks().iter().filter(|t| t.title == "Haircut" && t.status == Status::Open && !t.is_template()).cloned().collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].start_date, Some(crate::domain::day::from_text("2026-10-31").unwrap()));
}

#[test]
fn when_with_time_sets_reminder() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nCall mom\nwtomorrow 9:00\n", now);
    let t = find(&app, "Call mom");
    assert_eq!(t.start_date, Some(crate::domain::day::from_text("2026-10-11").unwrap()));
    assert_eq!(t.reminder, chrono::NaiveTime::from_hms_opt(9, 0, 0));
}

#[test]
fn reminders_notify_once() {
    use std::sync::{Arc, Mutex};
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    let sent: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = sent.clone();
    app.set_notifier(Box::new(move |title: &str, _body: &str| {
        sink.lock().unwrap().push(title.to_string());
        true
    }));
    keys(&mut app, "1nCall mom\nwtoday 11:00\n", now);
    app.handle(AppEvent::Tick, now + Duration::minutes(30));
    assert!(sent.lock().unwrap().is_empty());
    app.handle(AppEvent::Tick, now + Duration::minutes(61));
    app.handle(AppEvent::Tick, now + Duration::minutes(62));
    assert_eq!(*sent.lock().unwrap(), ["Call mom"]);
}

#[test]
fn new_title_with_date_schedules_it() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nPay rent tomorrow\n", now);
    let t = find(&app, "Pay rent");
    assert_eq!(t.start_date, Some(crate::domain::day::from_text("2026-10-11").unwrap()));
    assert_eq!(task_titles(&app), Vec::<String>::new(), "scheduled, so it left the Inbox");
    keys(&mut app, "nCall Tom\n", now);
    assert_eq!(task_titles(&app), ["Call Tom"], "no date in that title");
}

#[test]
fn search_finds_across_lists_and_jumps() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\n", now);
    keys(&mut app, "PKitchen\nnPaint walls\nNuse blue", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    let kitchen = find_kind(&app, "Kitchen", Kind::Project).id;
    keys(&mut app, "2F", now);
    assert!(matches!(app.mode(), Mode::Search(_)));
    keys(&mut app, "blue\n", now);
    assert_eq!(app.place(), Place::Project(kitchen), "found through its notes");
    assert_eq!(app.selected_task().unwrap().title, "Paint walls");
    keys(&mut app, "Fmilk\n", now);
    assert_eq!(app.place(), Place::List(ListId::Inbox));
    assert_eq!(app.selected_task().unwrap().title, "Buy milk");
    key(&mut app, KeyCode::Backspace, now);
    assert_eq!(app.place(), Place::Project(kitchen), "search jumps are remembered for Backspace");
}

#[test]
fn search_finds_logged_todos_in_the_logbook() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Immediately, now);
    keys(&mut app, "PKitchen\nnPaint walls\nx", now);
    assert_eq!(find(&app, "Paint walls").status, Status::Completed);
    keys(&mut app, "Fpaint\n", now);
    assert_eq!(app.place(), Place::List(ListId::Logbook), "logged, so it's shown in the Logbook");
    assert_eq!(app.selected_task().unwrap().title, "Paint walls");
}

#[test]
fn empty_trash_key_only_acts_in_the_trash() {
    let now = at(9, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nJunk\nd", now);
    keys(&mut app, "E", now);
    assert!(matches!(app.mode(), Mode::Normal), "no confirmation outside the Trash");
    assert!(app.status().is_some_and(|s| s.contains("Trash")), "{:?}", app.status());
    keys(&mut app, "7", now);
    assert_eq!(task_titles(&app), ["Junk"]);
}

#[test]
fn filtering_upcoming_hides_empty_days() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nDentist\nw+3d\n", now);
    keys(&mut app, "3", now);
    assert!(titles(&app).contains(&"# Tomorrow".to_string()), "unfiltered, the week is laid out");
    keys(&mut app, "/dent\n", now);
    assert_eq!(titles(&app), ["# Tue 13", "Dentist"]);
    keys(&mut app, "/zzz\n", now);
    assert_eq!(titles(&app), ["(No matches)"]);
}

#[test]
fn repeating_todos_appear_once_in_their_project_and_area() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\nnWater plants\nRdaily\n", now);
    assert_eq!(task_titles(&app), ["Water plants"], "the hidden repeat template is not a row");
    let kitchen = find_kind(&app, "Kitchen", Kind::Project).id;
    assert_eq!(crate::domain::rules::progress(app.world(), kitchen), (0, 1));
    keys(&mut app, "AHome\nnFeed cat\nRweekly\n", now);
    assert!(matches!(app.place(), Place::Area(_)), "{:?}", app.place());
    assert_eq!(task_titles(&app), ["Feed cat"]);
}

#[test]
fn esc_asks_before_discarding_edited_notes() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nCall bank\nNask about fees\x1b", now);
    assert!(matches!(app.mode(), Mode::EditNotes(..)), "the first Esc only warns");
    assert!(app.status().is_some_and(|s| s.contains("Esc again")), "{:?}", app.status());
    keys(&mut app, "\x1b", now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert_eq!(find(&app, "Call bank").notes, "");
    keys(&mut app, "N\x1b", now);
    assert!(matches!(app.mode(), Mode::Normal), "nothing typed, nothing to lose: Esc closes at once");
}

#[test]
fn new_todos_in_a_tag_filtered_list_get_that_tag() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nDraft report\nTwork\n", now);
    keys(&mut app, "#work\n", now);
    assert!(app.tag_filter().is_some());
    keys(&mut app, "nSend report\n", now);
    assert_eq!(task_titles(&app), ["Draft report", "Send report"], "it stays visible");
    let send = find(&app, "Send report");
    assert_eq!(app.world().tags_of(send.id).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["work"]);
}

#[test]
fn pasted_text_is_text_not_commands() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\n", now);
    app.handle(AppEvent::Paste("x d\nq".to_string()), now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert_eq!(find(&app, "Buy milk").status, Status::Open, "a paste in the list runs no keys");
    assert!(!app.should_quit());
    keys(&mut app, "un", now);
    app.handle(AppEvent::Paste("Call the bank\r\nabout fees".to_string()), now);
    keys(&mut app, "\n", now);
    assert_eq!(task_titles(&app), ["Buy milk", "Call the bank about fees"], "lines join in a title");
    keys(&mut app, "N", now);
    app.handle(AppEvent::Paste("line one\r\nline two".to_string()), now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    assert_eq!(find(&app, "Call the bank about fees").notes, "line one\nline two", "notes keep lines");
}

#[test]
fn titles_and_deadlines_use_the_chosen_date_format() {
    let now = at(10, 10);
    let config = Config { date_order: crate::domain::parse::DateOrder::DayMonthYear, ..Config::default() };
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now).unwrap();
    keys(&mut app, "1nPay rent 20-10-2026\n", now);
    assert_eq!(find(&app, "Pay rent").start_date, crate::domain::day::from_text("2026-10-20"));
    keys(&mut app, "nTaxes\n!31/12/2026\n", now);
    assert_eq!(find(&app, "Taxes").deadline, crate::domain::day::from_text("2026-12-31"));
    keys(&mut app, "!", now);
    match app.mode() {
        Mode::Deadline(editor, _) => assert_eq!(editor.text(), "31-12-2026", "shown the way it is typed"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn new_todo_with_markers_lands_in_project_and_area() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\nPKitchen\n", now);
    let home = app.world().areas[0].id;
    let kitchen = find_kind(&app, "Kitchen", Kind::Project).id;
    keys(&mut app, "1nBuy paint +kit tomorrow\n", now);
    let paint = find(&app, "Buy paint");
    assert_eq!((paint.project, paint.start_date), (Some(kitchen), crate::domain::day::from_text("2026-10-11")));
    assert!(app.status().is_some_and(|s| s.contains("Kitchen")), "{:?}", app.status());
    keys(&mut app, "nCall plumber %home\n", now);
    let call = find(&app, "Call plumber");
    assert_eq!((call.area, call.start), (Some(home), Start::Anytime), "a marker takes it out of the Inbox");
    keys(&mut app, "nScore +1 for this\n", now);
    assert_eq!(find(&app, "Score +1 for this").project, None, "unknown markers stay text");
}

#[test]
fn tab_completes_markers_and_cycles() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\nPKids party\n1nBuy cake +ki", now);
    let text = |app: &App| match app.mode() {
        Mode::EditTitle(editor, _) => editor.text().to_string(),
        other => panic!("{other:?}"),
    };
    key(&mut app, KeyCode::Tab, now);
    assert_eq!(text(&app), "Buy cake +Kids party");
    key(&mut app, KeyCode::Tab, now);
    assert_eq!(text(&app), "Buy cake +Kitchen");
    key(&mut app, KeyCode::Tab, now);
    assert_eq!(text(&app), "Buy cake +Kids party", "cycles");
    keys(&mut app, " friday\n", now);
    let cake = find(&app, "Buy cake");
    assert_eq!(cake.project, Some(find_kind(&app, "Kids party", Kind::Project).id));
    assert_eq!(cake.start_date, crate::domain::day::from_text("2026-10-16"));
}

#[test]
fn line_preview_shows_where_it_goes() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\nPKids party\n1nBuy paint +kit tomorrow", now);
    assert_eq!(app.line_preview().as_deref(), Some("→ Kitchen · Tomorrow"));
    keys(&mut app, "\x1b\x1bnBuy cake +ki", now);
    assert_eq!(app.line_preview().as_deref(), Some("→ Inbox · \"+ki\" matches Kids party, Kitchen"));
    keys(&mut app, "\x1b\x1bnPlain", now);
    assert_eq!(app.line_preview(), None);
}

fn shift(app: &mut App, code: KeyCode, now: DateTime<Local>) {
    app.handle(AppEvent::Key(KeyEvent::new(code, KeyModifiers::SHIFT)), now);
}

fn marked_titles(app: &App) -> Vec<String> {
    let mut titles: Vec<String> =
        app.marked().iter().map(|id| app.tasks().iter().find(|t| t.id == *id).unwrap().title.clone()).collect();
    titles.sort();
    titles
}

#[test]
fn v_marks_and_actions_apply_to_all() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnB\nnC\nggvjjv", now);
    assert_eq!(marked_titles(&app), ["A", "C"]);
    keys(&mut app, "x", now);
    let status = |app: &App, t: &str| find(app, t).status;
    assert_eq!((status(&app, "A"), status(&app, "B"), status(&app, "C")), (Status::Completed, Status::Open, Status::Completed));
    keys(&mut app, "x", now);
    assert_eq!((status(&app, "A"), status(&app, "C")), (Status::Open, Status::Open), "all done: x reopens all");
    keys(&mut app, "kv", now);
    assert_eq!(marked_titles(&app), ["A", "B", "C"]);
    keys(&mut app, "v", now);
    assert_eq!(marked_titles(&app), ["A", "C"], "v again unmarks");
}

#[test]
fn shift_arrows_extend_marks() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnB\nnC\nnD\ngg", now);
    shift(&mut app, KeyCode::Down, now);
    shift(&mut app, KeyCode::Down, now);
    assert_eq!(marked_titles(&app), ["A", "B", "C"]);
    assert_eq!(app.selected_task().unwrap().title, "C");
}

#[test]
fn esc_clears_marks_before_filter() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nApple\nnAvocado\nnBean\n/a\nv", now);
    assert_eq!(marked_titles(&app).len(), 1);
    keys(&mut app, "\x1b", now);
    assert!(app.marked().is_empty());
    assert_eq!(app.filter(), "a", "the filter stays for the next Esc");
    keys(&mut app, "\x1b", now);
    assert_eq!(app.filter(), "");
}

#[test]
fn one_undo_for_a_marked_batch() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnB\nnC\nggvjjvd", now);
    assert_eq!(task_titles(&app), ["B"]);
    keys(&mut app, "u", now);
    assert_eq!(task_titles(&app), ["A", "B", "C"]);
}

#[test]
fn marks_drop_rows_that_leave_and_clear_on_place_change() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nnB\nnC\nggvjv", now);
    assert_eq!(marked_titles(&app), ["A", "B"]);
    keys(&mut app, "t", now);
    assert_eq!(task_titles(&app), ["C"], "both went to Today");
    assert!(app.marked().is_empty(), "rows that left the view are unmarked");
    keys(&mut app, "v2", now);
    assert!(app.marked().is_empty(), "changing lists clears marks");
}

#[test]
fn prompts_apply_to_every_marked_row() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nA\nTwork, home\nnB\nTwork\nnC\nggvjv", now);
    keys(&mut app, "T", now);
    match app.mode() {
        Mode::Prompt(_, editor) => assert_eq!(editor.text(), "work", "prefilled with the shared tags"),
        other => panic!("{other:?}"),
    }
    keys(&mut app, ", urgent\n", now);
    let tags = |app: &App, t: &str| {
        let id = find(app, t).id;
        app.world().tags_of(id).iter().map(|t| t.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(tags(&app, "A"), ["work", "urgent"]);
    assert_eq!(tags(&app, "B"), ["work", "urgent"]);
    assert!(tags(&app, "C").is_empty());
    keys(&mut app, "wtomorrow\n", now);
    let tomorrow = crate::domain::day::from_text("2026-10-11");
    assert_eq!((find(&app, "A").start_date, find(&app, "B").start_date), (tomorrow, tomorrow));
    assert_eq!(find(&app, "C").start_date, None);
}

#[test]
fn settings_popup_changes_and_saves() {
    use crate::config::Icons;
    use crate::domain::parse::DateOrder;
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omatodo/config.toml");
    let mut app = app_with(LogbookMode::Daily, now);
    app.set_config_path(path.clone());
    keys(&mut app, ",", now);
    assert!(matches!(app.mode(), Mode::Settings(0)));
    keys(&mut app, "jl", now);
    assert_eq!(app.config().date_order, DateOrder::DayMonthYear);
    keys(&mut app, "jjl", now);
    assert_eq!(app.config().icons, Icons::Ascii);
    keys(&mut app, "jjjjh", now);
    assert_eq!(app.config().deadline_time, chrono::NaiveTime::from_hms_opt(8, 30, 0).unwrap());
    keys(&mut app, "k ", now);
    assert!(!app.config().notify_deadlines, "Space toggles too");
    keys(&mut app, "\x1b", now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert_eq!(Config::load_from(&path), (app.config().clone(), None), "every change is saved");
}

fn record_jobs(app: &mut App) -> std::sync::Arc<std::sync::Mutex<Vec<Job>>> {
    let jobs: std::sync::Arc<std::sync::Mutex<Vec<Job>>> = Default::default();
    let sink = jobs.clone();
    app.set_jobs(Box::new(move |job| sink.lock().unwrap().push(job)));
    jobs
}

fn holidays_job(country: &str, year: i32) -> Job {
    Job::Holidays { country: country.to_string(), year }
}

#[test]
fn holiday_prompt_until_a_country_or_turned_off() {
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut app = app_with(LogbookMode::Daily, now);
    app.set_config_path(path.clone());
    record_jobs(&mut app);
    app.holidays_at_start();
    assert!(matches!(app.mode(), Mode::HolidayPrompt));
    keys(&mut app, "n", now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert!(app.config().holiday_prompt, "not now: ask again next start");
    app.holidays_at_start();
    assert!(matches!(app.mode(), Mode::HolidayPrompt));
    keys(&mut app, "d", now);
    assert!(!app.config().holiday_prompt);
    assert!(!Config::load_from(&path).0.holiday_prompt, "saved");
    app.holidays_at_start();
    assert!(matches!(app.mode(), Mode::Normal), "don't ask again");
}

#[test]
fn picking_a_country_fetches_this_year_and_next() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    let jobs = record_jobs(&mut app);
    app.holidays_at_start();
    keys(&mut app, "\n", now);
    assert!(matches!(app.mode(), Mode::Countries(_)));
    assert_eq!(*jobs.lock().unwrap(), [Job::Countries], "the country list is fetched only now");
    let countries = vec![("FR".to_string(), "France".to_string()), ("IT".to_string(), "Italy".to_string())];
    app.handle(AppEvent::CountriesFetched(Ok(countries)), now);
    keys(&mut app, "ital\n", now);
    assert_eq!(app.config().holidays.as_deref(), Some("IT"));
    assert_eq!(jobs.lock().unwrap()[1..], [holidays_job("IT", 2026), holidays_job("IT", 2027)]);
    let day = |t: &str| crate::domain::day::from_text(t).unwrap();
    let days = vec![(day("2026-10-12"), "Test day".to_string()), (day("2026-12-25"), "Natale".to_string())];
    app.handle(AppEvent::HolidaysFetched { country: "IT".into(), year: 2026, result: Ok(days) }, now);
    keys(&mut app, "3", now);
    let rows = titles(&app);
    assert!(rows.contains(&"# Mon 12 · Test day".to_string()), "{rows:?}");
    assert!(rows.contains(&"· Dec 25 Natale".to_string()), "a month with a holiday shows it: {rows:?}");
    jobs.lock().unwrap().clear();
    app.holidays_at_start();
    assert!(jobs.lock().unwrap().is_empty(), "fetched or already asked: nothing new");
}

#[test]
fn failed_holiday_fetch_reports_and_keeps_going() {
    let now = at(10, 10);
    let config = Config { holidays: Some("IT".into()), ..Config::default() };
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now).unwrap();
    let jobs = record_jobs(&mut app);
    app.holidays_at_start();
    assert!(matches!(app.mode(), Mode::Normal), "a country is set: no question");
    assert_eq!(*jobs.lock().unwrap(), [holidays_job("IT", 2026), holidays_job("IT", 2027)]);
    let failed = AppEvent::HolidaysFetched { country: "IT".into(), year: 2026, result: Err("could not reach the holiday service".into()) };
    app.handle(failed, now);
    assert!(app.status().is_some_and(|s| s.contains("could not reach")), "{:?}", app.status());
    keys(&mut app, "1nStill works\n", now);
    assert_eq!(task_titles(&app), ["Still works"]);
}

#[test]
fn u_opens_a_link_or_offers_a_choice() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nNone\nnOne\nNdocs https://a.io/x", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    keys(&mut app, "U", now);
    assert_eq!(app.take_open_url().as_deref(), Some("https://a.io/x"));
    assert_eq!(app.take_open_url(), None, "taken once");
    keys(&mut app, "kU", now);
    assert!(app.status().is_some_and(|s| s.contains("No links")), "{:?}", app.status());
    keys(&mut app, "jNdocs https://a.io/x and https://b.io", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    keys(&mut app, "U", now);
    assert!(matches!(app.mode(), Mode::Links(_)));
    keys(&mut app, "b.io\n", now);
    assert_eq!(app.take_open_url().as_deref(), Some("https://b.io"));
}

#[test]
fn ctrl_o_hands_notes_to_the_editor_and_back() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nPlan trip\nNdraft", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL)), now);
    assert_eq!(app.take_external_edit().as_deref(), Some("draft"));
    app.finish_external_edit("edited\nin nvim".to_string());
    match app.mode() {
        Mode::EditNotes(area, _) => assert_eq!(area.text(), "edited\nin nvim"),
        other => panic!("{other:?}"),
    }
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)), now);
    assert_eq!(find(&app, "Plan trip").notes, "edited\nin nvim");
}

#[test]
fn one_title_sets_repeat_time_tags_and_deadline() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PWork\n1nSeed\nTcalls\n", now);
    keys(&mut app, "nStandup +work #calls weekdays 9:30 by oct 20\n", now);
    let standup = find(&app, "Standup");
    let day = |t: &str| crate::domain::day::from_text(t);
    assert_eq!(standup.project, Some(find_kind(&app, "Work", Kind::Project).id));
    assert_eq!(standup.start_date, day("2026-10-12"), "weekdays start on Monday (today is Saturday)");
    assert_eq!(standup.reminder, chrono::NaiveTime::from_hms_opt(9, 30, 0));
    assert_eq!(standup.deadline, day("2026-10-20"));
    assert!(standup.repeat_template.is_some(), "it repeats");
    let tags: Vec<String> = app.world().tags_of(standup.id).iter().map(|t| t.title.clone()).collect();
    assert_eq!(tags, ["calls"]);
    keys(&mut app, "1nCall mom 9am friday\n", now);
    let call = find(&app, "Call mom");
    assert_eq!((call.start_date, call.reminder), (day("2026-10-16"), chrono::NaiveTime::from_hms_opt(9, 0, 0)));
}

#[test]
fn the_when_prompt_takes_any_order_and_repeats() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nGym\nw7am every mon,thu\n", now);
    let gym = find(&app, "Gym");
    assert_eq!(gym.start_date, crate::domain::day::from_text("2026-10-12"));
    assert_eq!(gym.reminder, chrono::NaiveTime::from_hms_opt(7, 0, 0));
    assert!(gym.repeat_template.is_some());
}

#[test]
fn paste_makes_one_todo_per_line() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n1nFirst\nnLast\nk", now);
    assert_eq!(app.selected_task().unwrap().title, "First");
    let pasted = "- Buy milk\n\n* [ ] Call mom friday\n  2) Fix tap +kit\n• Read\n   \n[x] Water plants\n";
    app.handle(AppEvent::Paste(pasted.to_string()), now);
    assert_eq!(task_titles(&app), ["First", "Buy milk", "Read", "Water plants", "Last"], "in order, after the selection");
    assert_eq!(find(&app, "Fix tap").project, Some(find_kind(&app, "Kitchen", Kind::Project).id), "each line is parsed");
    assert_eq!(find(&app, "Call mom").start_date, crate::domain::day::from_text("2026-10-16"));
    assert_eq!(app.status(), Some("Added 5 to-dos"));
    assert_eq!(app.selected_task().unwrap().title, "Water plants", "the cursor ends on the last one");

    app.handle(AppEvent::Paste("Just one".to_string()), now);
    assert_eq!(find(&app, "Just one").start, Start::Inbox, "a single line makes a to-do too");
    let many: String = (1..=205).map(|n| format!("Item {n}\n")).collect();
    app.handle(AppEvent::Paste(many), now);
    assert!(app.tasks().iter().any(|t| t.title == "Item 200") && !app.tasks().iter().any(|t| t.title == "Item 201"));
    assert_eq!(app.status(), Some("Added 200 to-dos · 5 more lines skipped (200 at most)"));
}

#[test]
fn paste_is_one_undo_step() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nFirst\n", now);
    app.handle(AppEvent::Paste("One\nTwo\nThree".to_string()), now);
    assert_eq!(task_titles(&app), ["First", "One", "Two", "Three"]);
    keys(&mut app, "u", now);
    assert_eq!(task_titles(&app), ["First"]);
}

#[test]
fn paste_refused_in_logbook_and_trash() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    for list in ["6", "7"] {
        keys(&mut app, list, now);
        app.handle(AppEvent::Paste("One\nTwo".to_string()), now);
        assert!(app.tasks().is_empty(), "nothing added in list {list}");
        assert!(app.status().is_some_and(|s| s.starts_with("Can't add to-dos")), "{:?}", app.status());
    }
}

#[test]
fn timed_todos_sort_first_by_time() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2nUntimed\nnLate 5pm\nnEarly 9am\nnRead tonight\nnDinner tonight 8pm\n", now);
    assert_eq!(task_titles(&app), ["Early", "Late", "Dinner", "Read", "Untimed"], "by time, ahead of untimed (each new one below the cursor); tonight is Today");
    keys(&mut app, "3nBuy bread tomorrow\nnDentist tomorrow 2pm\nnGym tomorrow 7am\n", now);
    let titles = task_titles(&app);
    let at = |t: &str| titles.iter().position(|x| x == t).unwrap();
    assert!(at("Gym") < at("Dentist") && at("Dentist") < at("Buy bread"), "on an Upcoming day too: {titles:?}");
}

#[test]
fn a_paste_that_adds_nothing_says_nothing() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1", now);
    app.handle(AppEvent::Paste("\n   \r\n-\n- [ ]\n* \n1.\n".to_string()), now);
    assert!(app.tasks().is_empty(), "bare list markers are not to-dos");
    assert_eq!(app.status(), None);
}

#[test]
fn moving_against_the_time_order_says_why() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    let why = Some("Timed to-dos stay in time order · w changes the time");
    keys(&mut app, "2nRead\nnStandup 9am\n", now);
    assert_eq!(task_titles(&app), ["Standup", "Read"]);
    assert_eq!(app.selected_task().unwrap().title, "Standup");
    keys(&mut app, "J", now);
    assert_eq!((task_titles(&app), app.status()), (vec!["Standup".to_string(), "Read".to_string()], why), "a timed to-do");
    keys(&mut app, "jK", now);
    assert_eq!(app.status(), why, "an untimed one against a timed neighbor");
    keys(&mut app, "nWrite\nK", now);
    assert_eq!((task_titles(&app), app.status()), (vec!["Standup".to_string(), "Write".to_string(), "Read".to_string()], None), "untimed ones still reorder");
}

fn editing_text(app: &App) -> Option<String> {
    match app.mode() {
        Mode::EditTitle(editor, _) => Some(editor.text().to_string()),
        _ => None,
    }
}

fn question(app: &App) -> Option<String> {
    match app.line_help() {
        Some(crate::domain::title::Help::Question(text)) => Some(text),
        _ => None,
    }
}

#[test]
fn new_project_asks_then_creates_in_area() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\n1nFix fence +Garden work %Home tomorrow\n", now);
    assert!(!app.tasks().iter().any(|t| t.title.contains("Fix fence")), "nothing added before the answer");
    assert_eq!(question(&app).as_deref(), Some("Create project \"Garden work\"?"));
    keys(&mut app, "\n", now);
    let garden = find_kind(&app, "Garden work", Kind::Project);
    let home = app.world().areas.iter().find(|a| a.title == "Home").unwrap().id;
    assert_eq!(garden.area, Some(home), "a new project goes into the line's area");
    let fence = find(&app, "Fix fence");
    assert_eq!((fence.project, fence.start_date), (Some(garden.id), crate::domain::day::from_text("2026-10-11")));
    assert!(matches!(app.mode(), Mode::Normal));

    keys(&mut app, "1nCall Anna #urgent %Errands\n", now);
    assert_eq!(question(&app).as_deref(), Some("Create area \"Errands\" and tag \"urgent\"?"));
    keys(&mut app, "\n", now);
    let anna = find(&app, "Call Anna");
    assert_eq!(app.world().areas.iter().find(|a| Some(a.id) == anna.area).map(|a| a.title.as_str()), Some("Errands"));
    assert_eq!(app.world().tags_of(anna.id).iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["urgent"]);
}

#[test]
fn question_esc_and_typing_go_back() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nFix fence +Garden\n", now);
    assert!(question(&app).is_some());
    keys(&mut app, "\x1b", now);
    assert_eq!((editing_text(&app).as_deref(), question(&app)), (Some("Fix fence +Garden"), None), "Esc goes back to the line");
    keys(&mut app, "\n", now);
    assert!(question(&app).is_some(), "Enter asks again");
    keys(&mut app, "s", now);
    assert_eq!((editing_text(&app).as_deref(), question(&app)), (Some("Fix fence +Gardens"), None), "a key goes back and is typed");
    keys(&mut app, "\x1b", now);
    assert!(app.tasks().is_empty(), "nothing was added or created: {:?}", app.tasks().iter().map(|t| &t.title).collect::<Vec<_>>());
}

#[test]
fn a_paste_during_the_question_asks_again() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nFix fence +Garden\n", now);
    assert!(question(&app).is_some());
    app.handle(AppEvent::Paste("s".to_string()), now);
    assert_eq!((editing_text(&app).as_deref(), question(&app)), (Some("Fix fence +Gardens"), None), "the paste goes into the line");
    keys(&mut app, "\n", now);
    assert!(app.tasks().is_empty(), "the changed line is not created without asking");
    assert_eq!(question(&app).as_deref(), Some("Create project \"Gardens\"?"));
}

#[test]
fn one_undo_removes_todo_and_new_names() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nFix fence +Garden #outdoor\n\n", now);
    assert_eq!(find(&app, "Fix fence").project, Some(find_kind(&app, "Garden", Kind::Project).id));
    keys(&mut app, "u", now);
    assert!(app.tasks().is_empty());
    assert!(app.world().tags.is_empty());
}

#[test]
fn tab_takes_the_suggestion() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n1nBuy +Kitchn paint", now);
    assert!(app.line_help().is_some_and(|h| h.text().contains("did you mean Kitchen? Tab")), "{:?}", app.line_help());
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)), now);
    assert_eq!(editing_text(&app).as_deref(), Some("Buy +Kitchen paint"));
    keys(&mut app, "\n", now);
    assert_eq!(question(&app), None);
    assert_eq!(find(&app, "Buy paint").project, Some(find_kind(&app, "Kitchen", Kind::Project).id));
}

#[test]
fn paste_asks_once_for_new_names() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1", now);
    app.handle(AppEvent::Paste("Fix fence +Garden\nWeed +Garden\nBuy milk #groceries\n".to_string()), now);
    assert!(app.tasks().is_empty(), "nothing before the answer");
    assert_eq!(app.status(), Some("Create project \"Garden\" and tag \"groceries\"? (y/n)"));
    keys(&mut app, "y", now);
    let garden = find_kind(&app, "Garden", Kind::Project).id;
    assert_eq!(app.tasks().iter().filter(|t| t.kind == Kind::Project).count(), 1, "created once");
    assert_eq!((find(&app, "Fix fence").project, find(&app, "Weed").project), (Some(garden), Some(garden)));
    assert_eq!(app.world().tags_of(find(&app, "Buy milk").id).len(), 1);

    app.handle(AppEvent::Paste("Rake +Orchard\n".to_string()), now);
    keys(&mut app, "x", now);
    assert!(!app.tasks().iter().any(|t| t.title.contains("Rake")), "any other key cancels the paste");
}

#[test]
fn idle_ticks_ask_for_no_redraw() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    app.handle(AppEvent::Tick, now);
    assert!(!app.handle(AppEvent::Tick, now), "nothing changed: no redraw (it would reset the cursor blink)");
    assert!(app.handle(AppEvent::Tick, now + chrono::Duration::minutes(1)), "a new minute redraws");
    assert!(app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)), now), "keys redraw");
}

#[test]
fn esc_twice_discards_a_typed_line() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy", now);
    keys(&mut app, "\x1b", now);
    assert_eq!((editing_text(&app).as_deref(), app.status()), (Some("Buy"), Some("Esc again discards · Enter saves")), "the first Esc keeps the line");
    keys(&mut app, "\x1b", now);
    assert!(editing_text(&app).is_none() && app.tasks().is_empty(), "the second discards it");

    keys(&mut app, "n\x1b", now);
    assert!(editing_text(&app).is_none(), "an empty line closes at once");
    keys(&mut app, "nKeep me\n", now);
    keys(&mut app, "i\x1b", now);
    assert!(editing_text(&app).is_none(), "an unchanged title closes at once");
    keys(&mut app, "i!\x1bx\x1b", now);
    assert_eq!(editing_text(&app).as_deref(), Some("Keep me!x"), "another key disarms, the next Esc arms again");
    keys(&mut app, "\x1b", now);
    assert_eq!(find(&app, "Keep me").title, "Keep me", "discarded: the title is as it was");
}

#[test]
fn undo_says_what_it_undid() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nu", now);
    assert_eq!(app.status(), Some("Undone: added \"Buy milk\""));
    ctrl_r(&mut app, now);
    assert_eq!(app.status(), Some("Redone: added \"Buy milk\""));
    keys(&mut app, "xu", now);
    assert_eq!(app.status(), Some("Undone: completed \"Buy milk\""));
    keys(&mut app, "tu", now);
    assert_eq!(app.status(), Some("Undone: scheduled \"Buy milk\""));
    app.handle(AppEvent::Paste("One\nTwo".to_string()), now);
    keys(&mut app, "u", now);
    assert_eq!(app.status(), Some("Undone: added \"One\" and 1 more"));
    keys(&mut app, "nThree\nKu", now);
    assert!(app.status().is_some_and(|s| s.starts_with("Undone: moved \"")), "a reorder is a move: {:?}", app.status());
}

#[test]
fn finder_reaches_everything() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\nPKitchen\n1nBuy milk\nTerrands\nnCall the bank about fees\n", now);
    keys(&mut app, "Fupc\n", now);
    assert_eq!(app.place(), Place::List(ListId::Upcoming), "a list");
    keys(&mut app, "Fkitch\n", now);
    assert_eq!(app.place(), Place::Project(find_kind(&app, "Kitchen", Kind::Project).id), "a project");
    keys(&mut app, "Fhome\n", now);
    assert!(matches!(app.place(), Place::Area(_)), "an area");
    keys(&mut app, "1Ferrnds\n", now);
    assert_eq!(app.tag_filter(), Some(app.world().tags[0].id), "a tag filters the list");
    keys(&mut app, "\x1b", now);
    keys(&mut app, "Fbnkfee\n", now);
    assert_eq!((app.place(), app.selected_task().map(|t| t.title.clone())), (Place::List(ListId::Inbox), Some("Call the bank about fees".to_string())), "a to-do, selected where it lives");
}

fn key_rows(app: &App) -> Vec<(String, bool)> {
    match app.mode() {
        Mode::Keys(picker) => picker.matches().iter().map(|m| (m.item.label.clone(), m.item.muted)).collect(),
        other => panic!("not the keys list: {other:?}"),
    }
}

#[test]
fn keys_here_first_rest_dim() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\n?", now);
    let rows = key_rows(&app);
    let first_dim = rows.iter().position(|(_, muted)| *muted).expect("some keys don't apply in the Inbox");
    assert!(rows[first_dim..].iter().all(|(_, muted)| *muted), "everything that applies comes first");
    let dim = |what: &str| rows.iter().find(|(label, _)| label.contains(what)).map(|(_, m)| *m);
    assert_eq!((dim("Complete"), dim("Restore"), dim("Empty the Trash"), dim("New heading")), (Some(false), Some(true), Some(true), Some(true)));
}

#[test]
fn typing_narrows_keys() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\n?dead", now);
    assert!(key_rows(&app)[0].0.contains("Deadline"), "{:?}", key_rows(&app));
    keys(&mut app, "\x1b?!", now);
    assert!(key_rows(&app)[0].0.contains("Deadline"), "a key finds its row: {:?}", key_rows(&app));
}

#[test]
fn keys_act_like_the_key() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nOne\nnTwo\n?complete\n", now);
    assert!(matches!(app.mode(), Mode::Normal));
    assert_eq!(find(&app, "Two").status, Status::Completed);
    keys(&mut app, "u", now);
    assert_eq!(find(&app, "Two").status, Status::Open, "one undo");
    keys(&mut app, "kvjv?complete\n", now);
    assert_eq!((find(&app, "One").status, find(&app, "Two").status), (Status::Completed, Status::Completed), "marked rows, as with x");
    keys(&mut app, "?when\n", now);
    assert!(matches!(app.mode(), Mode::When(..)), "a prompt opens as with w");
}

#[test]
fn reference_rows_do_nothing() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "?paste\n", now);
    assert!(matches!(app.mode(), Mode::Keys(_)), "Enter on a reference row keeps the list open");
    keys(&mut app, "?", now);
    assert!(matches!(app.mode(), Mode::Normal), "? closes it");
}

fn ctrl_r(app: &mut App, now: DateTime<Local>) {
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL)), now);
}

fn file_app(path: &std::path::Path, now: DateTime<Local>) -> App {
    let config = Config { logbook: LogbookMode::Daily, ..Config::default() };
    App::new(Store::open(path).unwrap(), config, Theme::ansi(), now).unwrap()
}

#[test]
fn undo_never_deletes_what_another_window_added() {
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omatodo.db");
    let mut app = file_app(&path, now);
    keys(&mut app, "1nBuy milk\n", now);
    // The quick-entry window (another process) adds a to-do while the app is open.
    let entry = crate::capture::Entry { title: "Call mom", ..Default::default() };
    crate::capture::add(&Store::open(&path).unwrap(), &entry, now, Default::default(), &mut |_| false).unwrap();
    app.handle(AppEvent::Tick, now);
    keys(&mut app, "u", now);
    let titles = |app: &App| app.tasks().iter().map(|t| t.title.clone()).collect::<Vec<_>>();
    assert!(titles(&app).contains(&"Call mom".to_string()), "{:?}", titles(&app));
    assert!(app.status().is_some_and(|s| s.contains("another window")), "{:?}", app.status());
    keys(&mut app, "nTea\nu", now);
    assert!(!titles(&app).contains(&"Tea".to_string()), "later changes can be undone again");
    assert!(titles(&app).contains(&"Call mom".to_string()));
}

#[test]
fn a_tick_shows_what_another_window_added() {
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omatodo.db");
    let mut app = file_app(&path, now);
    keys(&mut app, "1", now);
    let entry = crate::capture::Entry { title: "From quick entry", ..Default::default() };
    crate::capture::add(&Store::open(&path).unwrap(), &entry, now, Default::default(), &mut |_| false).unwrap();
    app.handle(AppEvent::Tick, now + Duration::seconds(1));
    assert_eq!(task_titles(&app), ["From quick entry"]);
}

#[test]
fn ticks_reload_only_when_something_changed() {
    assert!(!should_reload(5, 5, 100, 100), "same data, same minute");
    assert!(should_reload(5, 6, 100, 100), "another window wrote");
    assert!(should_reload(5, 5, 100, 101), "a new minute (reminders, midnight)");
}

#[test]
fn a_reminder_timer_with_nothing_to_do_keeps_undo() {
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omatodo.db");
    let mut app = file_app(&path, now);
    keys(&mut app, "1nBuy milk\n", now);
    let timer = Store::open(&path).unwrap();
    timer.run_repeats(now.date_naive(), now.timestamp()).unwrap();
    assert!(timer.due_reminders(now.naive_local()).unwrap().is_empty());
    keys(&mut app, "u", now);
    assert!(app.tasks().is_empty(), "{:?}", app.status());
}

#[test]
fn undo_restores_previous_state() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nx", now);
    assert_eq!(find(&app, "Buy milk").status, Status::Completed);
    keys(&mut app, "jkjk", now);
    keys(&mut app, "u", now);
    assert_eq!(find(&app, "Buy milk").status, Status::Open, "navigation does not use up undo steps");
    keys(&mut app, "u", now);
    assert!(app.tasks().is_empty(), "creating it is undone too");
    keys(&mut app, "u", now);
    assert_eq!(app.status(), Some("Nothing to undo"));
}

#[test]
fn redo_reapplies() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nx", now);
    keys(&mut app, "u", now);
    ctrl_r(&mut app, now);
    assert_eq!(find(&app, "Buy milk").status, Status::Completed);
    ctrl_r(&mut app, now);
    assert_eq!(app.status(), Some("Nothing to redo"));
}

#[test]
fn new_change_clears_redo() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nBuy milk\nx", now);
    keys(&mut app, "u", now);
    keys(&mut app, "s", now);
    ctrl_r(&mut app, now);
    assert_eq!(app.status(), Some("Nothing to redo"));
    assert_eq!(find(&app, "Buy milk").status, Status::Open);
}

#[test]
fn dim_keys_say_why() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "2?x complete\n", now);
    assert!(matches!(app.mode(), Mode::Keys(_)), "the list stays open");
    assert_eq!(app.status(), Some("Select a to-do first"));
    keys(&mut app, "\x1b?restore\n", now);
    assert_eq!(app.status(), Some("Only in the Trash"));
    keys(&mut app, "\x1b?heading\n", now);
    assert_eq!(app.status(), Some("Only in a project"));
    keys(&mut app, "\x1b1nNo links\n?links\n", now);
    assert_eq!(app.status(), Some("No links in its notes"));
    keys(&mut app, "\x1b6?new to-do below\n", now);
    assert_eq!(app.status(), Some("Not in the Logbook or Trash"));
}

#[test]
fn sidebar_keys_are_not_dim() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "AHome\nh?", now);
    let rows = key_rows(&app);
    for label in ["Edit the title", "Move to the Trash"] {
        let row = rows.iter().find(|(l, _)| l.ends_with(label)).unwrap();
        assert!(!row.1, "{label} renames or deletes the area from the sidebar");
    }
    keys(&mut app, "edit the title\n", now);
    assert!(matches!(app.mode(), Mode::Prompt(PromptKind::RenameArea(_), _)), "{:?}", app.mode());
}

#[test]
fn typed_case_breaks_ties() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "?X", now);
    assert!(key_rows(&app)[0].0.starts_with("X "), "X: Cancel first, {:?}", &key_rows(&app)[..2]);
    keys(&mut app, "\x1b?x", now);
    assert!(key_rows(&app)[0].0.starts_with("x "), "x: Complete first");
}

// ----- sync -----

struct SyncedPair {
    a: App,
    b: App,
    folder: tempfile::TempDir,
    _data: (tempfile::TempDir, tempfile::TempDir),
}

fn synced_pair(now: DateTime<Local>) -> SyncedPair {
    use crate::sync::setup::{Here, Joined};
    let folder = tempfile::tempdir().unwrap();
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (sa, sb) = (Store::in_memory().unwrap(), Store::in_memory().unwrap());
    let ea = Here::new(&sa, da.path(), "m").start(folder.path(), "correct horse battery", "laptop", now.timestamp_millis()).unwrap();
    let Joined::Ready(eb) = Here::new(&sb, db.path(), "m").join(folder.path(), "correct horse battery", "phone", now.timestamp_millis()).unwrap() else {
        panic!("an empty device joins")
    };
    let mut a = App::new(sa, Config::default(), Theme::ansi(), now).unwrap();
    a.set_sync(Some(ea));
    let mut b = App::new(sb, Config::default(), Theme::ansi(), now).unwrap();
    b.set_sync(Some(eb));
    SyncedPair { a, b, folder, _data: (da, db) }
}

fn files_in(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| if e.path().is_dir() { files_in(&e.path()) } else { 1 }).sum()).unwrap_or(0)
}

#[test]
fn edits_reach_another_window() {
    let now = at(10, 10);
    let SyncedPair { mut a, mut b, folder: _folder, _data } = synced_pair(now);
    keys(&mut a, "1nCall mom\n", now);
    a.handle(AppEvent::Tick, now + chrono::Duration::seconds(1));
    b.handle(AppEvent::SyncFolderChanged, now + chrono::Duration::seconds(1));
    assert!(b.handle(AppEvent::Tick, now + chrono::Duration::seconds(2)), "something arrived: redraw");
    keys(&mut b, "1", now + chrono::Duration::seconds(2));
    assert_eq!(task_titles(&b), ["Call mom"]);
}

#[test]
fn idle_sync_does_no_work() {
    let now = at(10, 10);
    let SyncedPair { mut a, folder, _data, .. } = synced_pair(now);
    let mut plain = app_with(LogbookMode::Daily, now);
    a.handle(AppEvent::Tick, now + chrono::Duration::seconds(1));
    plain.handle(AppEvent::Tick, now + chrono::Duration::seconds(1));
    let before = files_in(folder.path());
    for s in 2..=150 {
        let at = now + chrono::Duration::seconds(s);
        assert_eq!(a.handle(AppEvent::Tick, at), plain.handle(AppEvent::Tick, at), "sync adds no redraws (second {s})");
    }
    assert_eq!(files_in(folder.path()), before, "nothing written while nothing happens");
}

#[test]
fn undo_survives_an_idle_sync_round_in_another_process() {
    // With sync on, the reminder timer runs a round every minute; when nothing changed it must
    // write nothing, or the window would forget its undo steps every minute.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let folder = dir.path().join("Sync");
    std::fs::create_dir_all(&folder).unwrap();
    let now = at(12, 10);
    {
        let setup = Store::open(&db).unwrap();
        let here = crate::sync::setup::Here::new(&setup, dir.path(), &crate::sync::fingerprint(&db));
        here.start(&folder, "a long passphrase", "laptop", now.timestamp_millis()).unwrap();
    }
    let timer = Store::open(&db).unwrap();
    crate::sync::run_once(&timer, &db, now.timestamp_millis(), None).unwrap();
    let mut app = App::new(Store::open(&db).unwrap(), Config::default(), Theme::ansi(), now).unwrap();
    let engine = crate::sync::open(app.store_for_sync(), &db).unwrap().unwrap();
    app.set_sync(engine);
    keys(&mut app, "2nBuy milk\n\x1b", now);
    assert_eq!(titles(&app), ["Buy milk"]);
    // The window sends its own change on the next tick, then the timer's minute comes.
    app.handle(AppEvent::Tick, now + Duration::seconds(1));
    crate::sync::run_once(&timer, &db, now.timestamp_millis() + 60_000, None).unwrap();
    keys(&mut app, "u", now);
    assert_eq!(app.status(), Some("Undone: added \"Buy milk\""));
}


#[test]
fn a_sync_round_runs_off_the_window_and_its_result_comes_back() {
    // A sync folder on a slow network share must never freeze the window: the round is handed to
    // the binary's sync thread and comes back as an event.
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("omatodo.db");
    let folder = dir.path().join("Sync");
    std::fs::create_dir_all(&folder).unwrap();
    let now = at(12, 10);
    {
        let setup = Store::open(&db).unwrap();
        let here = crate::sync::setup::Here::new(&setup, dir.path(), &crate::sync::fingerprint(&db));
        here.start(&folder, "a long passphrase", "laptop", now.timestamp_millis()).unwrap();
    }
    let mut app = App::new(Store::open(&db).unwrap(), Config::default(), Theme::ansi(), now).unwrap();
    app.set_sync(crate::sync::open(app.store_for_sync(), &db).unwrap().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    app.set_sync_runner(Box::new(move |round| tx.send(round).unwrap()));
    keys(&mut app, "2nBuy milk\n\x1b", now);
    app.handle(AppEvent::Tick, now + Duration::seconds(1));
    let round = rx.try_recv().expect("the round was handed off");
    app.handle(AppEvent::Tick, now + Duration::seconds(2));
    assert!(rx.try_recv().is_err(), "one round at a time");
    app.handle(AppEvent::Tick, now + Duration::seconds(75));
    assert!(app.sync_problem().is_some_and(|p| p.contains("isn't answering")), "{:?}", app.sync_problem());
    // The sync thread's own connection does the round.
    let thread_store = Store::open(&db).unwrap();
    let report = crate::sync::run_once(&thread_store, &db, round.now_ms, Some(&round.palettes)).unwrap().unwrap();
    assert_eq!(report.sent, 1, "the window's edit went out");
    app.handle(AppEvent::Synced(Ok(report)), now + Duration::seconds(3));
    keys(&mut app, "u", now);
    assert_eq!(app.status(), Some("Undone: added \"Buy milk\""), "sending its own edit doesn't cost the window its undo");
}

#[test]
fn cursor_stays_in_range_when_rows_go() {
    let now = at(10, 10);
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::default();
    config.theme = crate::config::ThemeChoice::System;
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now).unwrap();
    app.set_config_path(dir.path().join("config.toml"));
    keys(&mut app, ",", now);
    keys(&mut app, &"j".repeat(12), now);
    assert!(matches!(app.mode(), Mode::Settings(12)), "the last of 13 rows");
    keys(&mut app, &"k".repeat(12), now);
    keys(&mut app, "l", now);
    assert_eq!(crate::app::settings::rows(app.config()).len(), 11);
    keys(&mut app, &"j".repeat(20), now);
    assert!(matches!(app.mode(), Mode::Settings(10)), "the cursor stops at the last of 11");
}

#[test]
fn pair_with_a_missing_theme() {
    let now = at(10, 10);
    let mut config = Config::default();
    config.theme = crate::config::ThemeChoice::System;
    config.light_theme = Some("not-installed-anywhere".into());
    let mut app = App::new(Store::in_memory().unwrap(), config, Theme::ansi(), now).unwrap();
    app.handle(AppEvent::SchemeChanged(true), now);
    assert!(app.status().is_some_and(|s| s.contains("not installed")), "{:?}", app.status());
}

#[test]
fn a_scheme_change_only_matters_for_the_pair() {
    let now = at(10, 10);
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now).unwrap();
    assert!(!app.wants_scheme_watch());
    app.handle(AppEvent::SchemeChanged(true), now);
    assert!(app.prefers_light());
    let dir = tempfile::tempdir().unwrap();
    app.set_config_path(dir.path().join("config.toml"));
    keys(&mut app, ",l", now);
    assert!(app.wants_scheme_watch(), "choosing the pair asks for the watcher");
    assert!(!app.wants_scheme_watch(), "once");
}

#[test]
fn an_edited_title_reads_as_a_new_line() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n1nBuy paint\n", now);
    assert_eq!(app.selected_task().unwrap().title, "Buy paint");
    keys(&mut app, "i +kit tomorrow 9am", now);
    assert_eq!(app.line_preview().as_deref(), Some("→ Kitchen · Tomorrow at 09:00"));
    assert!(!app.line_spans().is_empty(), "what it recognized is colored");
    keys(&mut app, "\n", now);
    let paint = find(&app, "Buy paint");
    assert_eq!(paint.project, Some(find_kind(&app, "Kitchen", Kind::Project).id));
    assert_eq!(paint.start_date, crate::domain::day::from_text("2026-10-11"));
    assert!(matches!(app.mode(), Mode::Normal));
    keys(&mut app, "u", now);
    let undone = find(&app, "Buy paint");
    assert_eq!((undone.project, undone.start_date), (None, None), "one undo puts it back");
}

#[test]
fn an_edited_title_naming_something_new_asks_first() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "1nFix fence\ni +Garden\n", now);
    assert_eq!(question(&app).as_deref(), Some("Create project \"Garden\"?"));
    assert_eq!(find(&app, "Fix fence").project, None, "nothing changes before the answer");
    keys(&mut app, "\n", now);
    assert_eq!(find(&app, "Fix fence").project, Some(find_kind(&app, "Garden", Kind::Project).id));
}

#[test]
fn tab_completes_while_editing_a_title() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n1nBuy tiles\ni +kit", now);
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)), now);
    assert_eq!(editing_text(&app).as_deref(), Some("Buy tiles +Kitchen"));
}

#[test]
fn a_projects_title_stays_text() {
    let now = at(10, 10);
    let mut app = app_with(LogbookMode::Daily, now);
    keys(&mut app, "PKitchen\n", now);
    let kitchen = find_kind(&app, "Kitchen", Kind::Project).id;
    app.show_place(Place::Project(kitchen), true);
    app.focus = Focus::Sidebar;
    keys(&mut app, "i tomorrow", now);
    assert_eq!(app.line_preview(), None, "a project's title is only text");
    keys(&mut app, "\n", now);
    assert_eq!(find_kind(&app, "Kitchen tomorrow", Kind::Project).start_date, None);
}

#[test]
fn undoing_a_new_repeat_leaves_no_copies_behind() {
    let now = Local.with_ymd_and_hms(2026, 10, 9, 10, 0, 0).single().unwrap();
    for typed in ["1nWater plants every 3 days\n", "1nGym\n", "1nGym every day\n"] {
        let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now).unwrap();
        keys(&mut app, typed, now);
        if typed == "1nGym\n" {
            // An existing to-do whose title becomes a repeat.
            keys(&mut app, "i", now);
            keys(&mut app, " every day\n", now);
        }
        app.handle(AppEvent::Tick, now + chrono::Duration::days(1));
        keys(&mut app, "u", now + chrono::Duration::days(1));
        assert_eq!(app.store_for_sync().integrity_check().unwrap(), "ok", "after {typed:?} and undo");
    }
}

#[test]
fn a_key_that_does_nothing_says_where_to_find_the_keys() {
    let now = Local.with_ymd_and_hms(2026, 10, 9, 10, 0, 0).single().unwrap();
    let mut app = App::new(Store::in_memory().unwrap(), Config::default(), Theme::ansi(), now).unwrap();
    keys(&mut app, "Z", now);
    assert_eq!(app.status(), Some("Z does nothing here · ? lists the keys"));
    keys(&mut app, "j", now);
    assert_eq!(app.status(), None, "the next key clears it");
}
