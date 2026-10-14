//! Random input where omatodo reads what it didn't write: typed lines, sync files from other
//! devices, imports, config and theme files. Nothing may panic, a database must stay sound, and
//! every list must still draw. `OMATODO_FUZZ_SEEDS=<n>` runs more seeds (e.g. 200 before a release).

use chrono::{Local, TimeZone};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use serde_json::{json, Map, Value};

use crate::app::{App, AppEvent};
use crate::config::Config;
use crate::domain::parse::DateOrder;
use crate::domain::title::{self, Places};
use crate::store::Store;
use crate::sync::format::{Change, ChangeFile, Checkpoint, DeviceFile, ThemeFile};
use crate::theme::Theme;

/// xorshift64*: reproducible from a seed, no dependency.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn seeds(default: u64) -> Vec<u64> {
    let n = std::env::var("OMATODO_FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(default);
    (1..=n).collect()
}

const TOKENS: &[&str] = &[
    "Buy", " milk", " ", "  ", "+", "+Kitchen", "+kit", "%", "%Home", "#", "#work", "#", "\"", "'", "every", " every ", "mon", ",",
    "thu", "weekdays", "daily", "after", "3", "days", "by", " by ", "before", "fri", "tomorrow", "tom", "today", "9am", "9:30",
    "25:99", "@", "2026-10-20", "2026-02-30", "20/10/2026", "10-20-2026", "+3", "3d", "2w", "next", "week", "month", "on", "at",
    "the", "1st", "31st", "é", "🙂", "東京", "\u{200b}", "\u{0301}", "a\u{0301}", "\t", "-", "—", "...", "99999999999999999999",
    "in", "none", "stop", "someday", "anytime", "inbox", ".", "!",
];

fn random_line(rng: &mut Rng) -> String {
    (0..rng.below(12)).map(|_| rng.pick(TOKENS)).collect()
}

fn places() -> Places {
    Places {
        projects: vec![(1, "Kitchen".into(), None), (2, "Kids".into(), Some(1))],
        areas: vec![(1, "Home".into())],
        tags: vec![(1, "work".into()), (2, "Über".into())],
    }
}

/// Every char boundary of `text`, to put a cursor on.
fn boundaries(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, _)| i).chain([text.len()]).collect()
}

#[test]
fn typed_lines_never_break_the_parsers() {
    let today = Local.with_ymd_and_hms(2026, 10, 10, 10, 0, 0).single().unwrap().date_naive();
    let places = places();
    for seed in seeds(20) {
        let mut rng = Rng::new(seed);
        for _ in 0..500 {
            let line = random_line(&mut rng);
            let order = rng.pick(&[DateOrder::default(), DateOrder::DayMonthYear, DateOrder::MonthDayYear]);
            let parsed = title::parse(&line, &places, today, order);
            for (range, _) in &parsed.spans {
                assert!(range.start <= range.end && range.end <= line.len(), "{line:?}: span {range:?}");
                assert!(line.is_char_boundary(range.start) && line.is_char_boundary(range.end), "{line:?}: span {range:?} cuts a character");
            }
            let _ = title::parse_markers(&line, &places);
            let _ = title::parse_keeping_text(&line, &places, today, order);
            let _ = title::schedule(&line, today, order);
            let _ = crate::domain::parse::parse_when(&line, today, order);
            let _ = crate::domain::repeat::parse_rule(&line);
            let _ = title::pasted_titles(&line);
            let at = rng.pick(&boundaries(&line));
            let _ = title::hint(&line[..at], &places);
            let _ = title::completions(&line[..at], &places);
            let _ = crate::fuzzy::find(&line[..at], &line);
            let _ = crate::fuzzy::rank(&line, "Buy milk +Kitchen", &line, "");
        }
    }
}

fn mutate(rng: &mut Rng, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for _ in 0..=rng.below(4) {
        if out.is_empty() {
            out.push(rng.next() as u8);
            continue;
        }
        let at = rng.below(out.len());
        match rng.below(4) {
            0 => out[at] = rng.next() as u8,
            1 => out.truncate(at),
            2 => out.insert(at, rng.pick(b"{}[]\":,\n0-9ex")),
            _ => {
                out.remove(at);
            }
        }
    }
    out
}

#[test]
fn damaged_sync_files_never_break_the_reader() {
    let change = br#"{"version":1,"history":"h","device":"A","number":1}
{"stamp":"1791676800000.0.A","uid":"t1","kind":"task","op":"create","fields":{"title":"Call mom","status":0,"start":0}}
"#;
    let checkpoint = br#"{"version":1,"history":"h","device":"A","covers":{"A":1},"items":{},"tombstones":{},"pending":[]}"#;
    let device = br#"{"version":1,"name":"Phone","active_ms":1,"seen":{"A":1}}"#;
    let theme = br##"{"version":1,"current":"x","palettes":{"x":{"fg":"#ffffff"}}}"##;
    for seed in seeds(20) {
        let mut rng = Rng::new(seed);
        for _ in 0..300 {
            for valid in [&change[..], &checkpoint[..], &device[..], &theme[..]] {
                let bytes = if rng.below(10) == 0 { (0..rng.below(64)).map(|_| rng.next() as u8).collect() } else { mutate(&mut rng, valid) };
                let _ = ChangeFile::from_bytes(&bytes);
                let _ = Checkpoint::from_bytes(&bytes);
                let _ = DeviceFile::from_bytes(&bytes);
                let _ = ThemeFile::from_bytes(&bytes);
            }
        }
    }
}

const UIDS: &[&str] = &["t1", "t2", "t3", "p1", "h1", "a1", "g1", "c1", "t1:g1", "t2:g1", "nope", "", "t1:", ":"];

fn random_value(rng: &mut Rng) -> Value {
    match rng.below(22) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(0),
        3 => json!(1),
        4 => json!(2),
        5 => json!(7),
        6 => json!(-1),
        7 => json!(i64::MAX),
        8 => json!(1.5),
        9 => json!(""),
        10 => json!("Call mom"),
        11 => json!("2026-10-10"),
        12 => json!("2026-02-30"),
        13 => json!("09:30"),
        14 => json!("25:99"),
        15 => json!("every mon"),
        16 => json!("x".repeat(5000)),
        17 => json!([]),
        18 => json!({}),
        19 => json!(u64::MAX),
        _ => json!(rng.pick(UIDS)),
    }
}

fn random_change(rng: &mut Rng) -> Option<Change> {
    let names: Vec<&str> = crate::sync::capture::TASK_FIELDS
        .iter()
        .chain(crate::sync::capture::CHECKLIST_FIELDS)
        .copied()
        .chain(["index", "today_index", "project", "area", "heading", "template", "task", "present", "bogus"])
        .collect();
    let mut fields = Map::new();
    for _ in 0..rng.below(8) {
        fields.insert(rng.pick(&names).to_string(), random_value(rng));
    }
    let change = json!({
        "stamp": format!("{}.{}.{}", rng.below(2_000_000_000_000), rng.below(3), rng.pick(&["A", "B"])),
        "uid": rng.pick(UIDS),
        "kind": rng.pick(&["task", "task", "area", "tag", "link", "checklist"]),
        "op": rng.pick(&["create", "create", "update", "update", "delete"]),
        "fields": fields,
        "base_notes": if rng.below(5) == 0 { json!("old line") } else { Value::Null },
    });
    serde_json::from_value(change).ok()
}

/// Every list drawn, at a usual size and a tiny one.
fn draw_every_list(store: Store, seed: u64) {
    let now = Local.with_ymd_and_hms(2026, 10, 10, 10, 0, 0).single().unwrap();
    let mut app = App::new(store, Config::default(), Theme::ansi(), now).unwrap();
    app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE)), now);
    for list in "1234567".chars() {
        app.handle(AppEvent::Key(KeyEvent::new(KeyCode::Char(list), KeyModifiers::NONE)), now);
        for (width, height) in [(80, 24), (12, 4)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut state = crate::ui::UiState::default();
            terminal.draw(|frame| crate::ui::draw(frame, &app, &mut state)).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        }
    }
}

#[test]
fn random_changes_from_another_device_keep_the_list_sound() {
    for seed in seeds(12) {
        let mut rng = Rng::new(seed);
        let file = tempfile::NamedTempFile::new().unwrap();
        let store = Store::open(file.path()).unwrap();
        let mut hlc = crate::sync::clock::Hlc::new("Z", None);
        for _ in 0..40 {
            let changes: Vec<Change> = (0..=rng.below(20)).filter_map(|_| random_change(&mut rng)).collect();
            let _ = crate::sync::apply::apply(&store, &changes, &mut hlc);
            if std::env::var("OMATODO_FUZZ_DEBUG").is_ok() {
                let problems = store.integrity_check().unwrap();
                assert_eq!(problems, "ok", "seed {seed}, after:\n{}", changes.iter().map(|c| serde_json::to_string(c).unwrap()).collect::<Vec<_>>().join("\n"));
            }
        }
        assert_eq!(store.integrity_check().unwrap(), "ok", "seed {seed}");
        draw_every_list(store, seed);
    }
}

#[test]
fn damaged_imports_are_refused_or_sound() {
    let source = Store::in_memory().unwrap();
    let now = Local.with_ymd_and_hms(2026, 10, 10, 10, 0, 0).single().unwrap();
    let mut app = App::new(source, Config::default(), Theme::ansi(), now).unwrap();
    for c in "n1nBuy milk +Kitchen tomorrow\n\nnGym every mon 7am #health\n\n".chars() {
        let code = if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) };
        app.handle(AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE)), now);
    }
    let export = crate::export::export_json(app.store_for_sync()).unwrap();
    for seed in seeds(10) {
        let mut rng = Rng::new(seed);
        for _ in 0..30 {
            let text = String::from_utf8_lossy(&mutate(&mut rng, export.as_bytes())).into_owned();
            let file = tempfile::NamedTempFile::new().unwrap();
            let store = Store::open(file.path()).unwrap();
            if crate::export::import_json(&store, &text).is_ok() {
                assert_eq!(store.integrity_check().unwrap(), "ok", "seed {seed}: an import let a broken list in");
                draw_every_list(store, seed);
            }
        }
    }
}

#[test]
fn damaged_config_and_theme_files_fall_back() {
    let config = "theme = \"tokyo-night\"\ndate_format = \"DD-MM-YYYY\"\nicons = \"nerd\"\nlogbook = \"daily\"\nkey_hints = true\n";
    let theme = "foreground = \"#c0caf5\"\nbackground = \"#1a1b26\"\naccent = \"#7aa2f7\"\ncolor1 = \"#f7768e\"\n";
    for seed in seeds(20) {
        let mut rng = Rng::new(seed);
        for _ in 0..200 {
            let _ = Config::parse(&String::from_utf8_lossy(&mutate(&mut rng, config.as_bytes())));
            let _ = Theme::parse(&String::from_utf8_lossy(&mutate(&mut rng, theme.as_bytes())));
        }
    }
}
