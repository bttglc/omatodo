//! The window under random keys: thousands of keys, pastes and clock jumps, drawn after each at a
//! random size, from several seeds. Nothing may panic and the database must stay sound.
//! `OMATODO_MONKEY_SEEDS=<n>` runs more seeds (e.g. 200 before a release); `OMATODO_MONKEY_SEED=<n>`
//! reruns one; `OMATODO_MONKEY_DEBUG=1` checks the database after every step and shows the last keys.

use chrono::{DateTime, Duration, Local, TimeZone};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;

use super::{App, AppEvent, Mode, PromptKind};
use crate::config::Config;
use crate::store::Store;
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
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// Keys omatodo binds, typed most often, so the monkey gets into every mode.
const COMMANDS: &str = "jkgGhlnoOiNTcmJKUtasIw!RxXdrELuPAH#/F,?vqy123456712345";
/// Text worth typing into fields: markers, schedules, accents, wide characters.
const WORDS: &[&str] = &[
    "Buy milk", " +Kitchen", " %Home", " #work", " tomorrow", " fri 9am", " every mon,thu 7am", " by fri", " weekdays",
    " every 3 days", " \"quoted\"", " +New project", " é", " 🙂", " 東京", " ", "+", "%", "#", "every", " https://a.io/x",
    "2026-02-30", " 25:99", " every month on the 31st",
];
const PASTES: &[&str] = &["one\ntwo\nthree", "", "\n\n", "a\tb", "Pay rent tomorrow", "🙂🙂🙂", "x\r\ny"];
const SIZES: &[(u16, u16)] = &[(1, 1), (8, 3), (20, 6), (40, 12), (80, 24), (121, 34), (200, 50)];

fn key(code: KeyCode, modifiers: KeyModifiers) -> AppEvent {
    AppEvent::Key(KeyEvent::new(code, modifiers))
}

fn random_event(rng: &mut Rng) -> Vec<AppEvent> {
    let plain = KeyModifiers::NONE;
    match rng.below(100) {
        0..=44 => {
            let c = COMMANDS.chars().nth(rng.below(COMMANDS.chars().count())).unwrap();
            vec![key(KeyCode::Char(c), plain)]
        }
        45..=59 => rng.pick(WORDS).chars().map(|c| key(KeyCode::Char(c), plain)).collect(),
        60..=74 => vec![key(*rng.pick(&[KeyCode::Enter, KeyCode::Enter, KeyCode::Esc, KeyCode::Esc, KeyCode::Tab, KeyCode::BackTab, KeyCode::Backspace, KeyCode::Delete]), plain)],
        75..=84 => vec![key(*rng.pick(&[KeyCode::Up, KeyCode::Down, KeyCode::Left, KeyCode::Right, KeyCode::Home, KeyCode::End, KeyCode::PageUp, KeyCode::PageDown]), plain)],
        85..=88 => vec![key(*rng.pick(&[KeyCode::Up, KeyCode::Down]), KeyModifiers::SHIFT)],
        89..=92 => vec![key(KeyCode::Char(*rng.pick(&['r', 's', 'w', 'u', 'a', 'e', 'p', 'n', 'o'])), KeyModifiers::CONTROL)],
        93..=95 => vec![AppEvent::Paste(rng.pick(PASTES).to_string())],
        96 => vec![AppEvent::ThemeChanged],
        97 => vec![AppEvent::SchemeChanged(rng.below(2) == 0)],
        _ => vec![AppEvent::Resize],
    }
}

fn seeds() -> Vec<u64> {
    if let Some(one) = std::env::var("OMATODO_MONKEY_SEED").ok().and_then(|s| s.parse().ok()) {
        return vec![one];
    }
    let n = std::env::var("OMATODO_MONKEY_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    (1..=n).collect()
}

fn start() -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 10, 9, 23, 30, 0).single().unwrap()
}

fn typed(app: &mut App, text: &str, now: DateTime<Local>) {
    for c in text.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            c => KeyCode::Char(c),
        };
        app.handle(key(code, KeyModifiers::NONE), now);
    }
}

/// Runs one seed; returns the modes it reached (their names).
fn run(seed: u64, steps: usize) -> std::collections::BTreeSet<String> {
    let mut reached = std::collections::BTreeSet::new();
    let mut rng = Rng::new(seed);
    let store_path = tempfile::NamedTempFile::new().unwrap();
    let open = |now| App::new(Store::open(store_path.path()).unwrap(), Config::default(), Theme::ansi(), now).unwrap();
    let debug = std::env::var("OMATODO_MONKEY_DEBUG").is_ok();
    let mut recent: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut now = start();
    let mut app = open(now);
    // The holiday question first, then a few to-dos to act on.
    typed(&mut app, "n", now);
    typed(&mut app, "1nBuy milk\nnCall mom friday 9am\nnGym every mon 7am\nnFile taxes by fri\n2nRead https://a.io/x and https://b.io/y\nPGarden\n\x1b", now);
    for step in 0..steps {
        // Out of a field or pop-up now and then, so the monkey keeps finding new places.
        let mut events = random_event(&mut rng);
        if *app.mode() != Mode::Normal && rng.below(6) == 0 {
            events = vec![key(KeyCode::Esc, KeyModifiers::NONE)];
        }
        for event in events {
            // Settings › Sync takes a folder: never let random typing create one on disk.
            let event = match (&event, app.mode()) {
                (AppEvent::Key(k), Mode::Prompt(PromptKind::SyncFolder, _)) if k.code == KeyCode::Enter => key(KeyCode::Esc, KeyModifiers::NONE),
                _ => event,
            };
            if debug {
                recent.push_back(format!("{event:?} in {:?}", app.mode()).chars().take(160).collect());
                if recent.len() > 40 {
                    recent.pop_front();
                }
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.handle(event.clone(), now)));
            let running = result.unwrap_or_else(|_| panic!("seed {seed}, step {step}: handling {event:?} panicked"));
            if !running {
                app = open(now);
            }
            if debug {
                let problems = Store::open(store_path.path()).unwrap().integrity_check().unwrap();
                assert_eq!(problems, "ok", "seed {seed}, step {step}; the last events:\n{}", Vec::from(recent.clone()).join("\n"));
            }
            let mode = format!("{:?}", app.mode());
            reached.insert(mode.split(['(', ' ', '{']).next().unwrap_or_default().to_string());
        }
        if rng.below(20) == 0 {
            now += Duration::minutes(*rng.pick(&[1, 30, 90, 60 * 24, 60 * 24 * 40]));
            app.handle(AppEvent::Tick, now);
        }
        let (width, height) = *rng.pick(SIZES);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut state = crate::ui::UiState::default();
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| terminal.draw(|frame| crate::ui::draw(frame, &app, &mut state)).map(|_| ())));
        assert!(drawn.is_ok(), "seed {seed}, step {step}: drawing at {width}×{height} panicked in mode {:?}", app.mode());
    }
    let store = Store::open(store_path.path()).unwrap();
    assert_eq!(store.integrity_check().unwrap(), "ok", "seed {seed}: the database is damaged");
    reached
}

#[test]
fn random_keys_never_break_the_window() {
    let mut reached = std::collections::BTreeSet::new();
    for seed in seeds() {
        reached.extend(run(seed, 2500));
    }
    // A monkey that never gets anywhere proves nothing: it must reach most of the window's modes.
    assert!(reached.len() >= 15, "only reached {reached:?}");
}
