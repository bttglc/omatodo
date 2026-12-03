//! `omatodo quick --serve`: quick entry for a window omatodo doesn't draw (the Omarchy overlay).
//! It reads one JSON line per key from stdin and answers each with the whole card, one JSON line,
//! so the overlay only draws. The keys go through the same `Quick` as the terminal window.

use std::io::{BufRead, Read, Write};

use anyhow::Result;
use chrono::{DateTime, Local};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::Deserialize;

use crate::capture::{Quick, QuickOutcome};
use crate::store::Store;
use crate::theme::Theme;
pub use crate::ui::Done;

/// One input line from the overlay.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Input {
    Key {
        key: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
    },
    Paste { paste: String },
    Width { width: usize },
}

/// The key an input line names: "char" (with `text`), "Enter", "Esc", "Tab", "BackTab",
/// "Backspace", "Delete", "Left", "Right", "Up", "Down", "Home", "End". Anything else is no key.
pub fn key_event(input: &Input) -> Option<KeyEvent> {
    let Input::Key { key, text, ctrl, alt, shift } = input else { return None };
    let code = match key.as_str() {
        "char" => KeyCode::Char(text.chars().next()?),
        "Enter" => KeyCode::Enter,
        "Esc" => KeyCode::Esc,
        "Tab" => KeyCode::Tab,
        "BackTab" => KeyCode::BackTab,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Left" => KeyCode::Left,
        "Right" => KeyCode::Right,
        "Up" => KeyCode::Up,
        "Down" => KeyCode::Down,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        _ => return None,
    };
    let mut modifiers = KeyModifiers::NONE;
    for (on, modifier) in [(*ctrl, KeyModifiers::CONTROL), (*alt, KeyModifiers::ALT), (*shift, KeyModifiers::SHIFT)] {
        if on {
            modifiers |= modifier;
        }
    }
    Some(KeyEvent::new(code, modifiers))
}

/// A quick-entry session: what is typed, where it is saved, the colors, and the room for the
/// lines under the input.
pub struct Session<'a> {
    pub quick: Quick,
    pub store: &'a Store,
    pub theme: Theme,
    pub width: usize,
}

/// Room for the lines under the input until the overlay says how wide it is.
pub const DEFAULT_WIDTH: usize = 60;

/// Maximum bytes read for one JSON protocol line on stdin (64 KiB).
const MAX_LINE_BYTES: usize = 64 * 1024;

/// Reads a single newline-terminated line up to `MAX_LINE_BYTES`; returns `Ok(None)` on EOF.
/// Lines exceeding the cap are drained to the next newline and returned empty (ignored).
fn read_bounded_line(reader: &mut impl BufRead) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = reader.by_ref().take((MAX_LINE_BYTES + 1) as u64).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE_BYTES && !buf.ends_with(b"\n") {
        // Drain the rest of the oversized line without buffering it.
        loop {
            let chunk = reader.fill_buf()?;
            if chunk.is_empty() {
                break;
            }
            if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                reader.consume(pos + 1);
                break;
            }
            let len = chunk.len();
            reader.consume(len);
        }
        return Ok(Some(String::new()));
    }
    if buf.ends_with(b"\n") {
        buf.pop();
        if buf.ends_with(b"\r") {
            buf.pop();
        }
    }
    Ok(Some(String::from_utf8(buf).unwrap_or_default()))
}

/// Writes the first card, then one card per input line; returns after a card that says it is
/// done (nothing more is read), or at the end of the input. `now` gives the time for each key;
/// `clipboard` is read on Ctrl+V.
pub fn serve(
    session: &mut Session,
    mut input: impl BufRead,
    mut output: impl Write,
    now: &dyn Fn() -> DateTime<Local>,
    clipboard: &dyn Fn() -> Option<String>,
) -> Result<Option<Done>> {
    let mut write = |session: &Session, done: Option<Done>| -> Result<()> {
        let mut card = crate::ui::card(&session.quick, &session.theme, now().date_naive(), session.width);
        card.done = done;
        writeln!(output, "{}", serde_json::to_string(&card)?)?;
        output.flush()?;
        Ok(())
    };
    write(session, None)?;
    while let Some(line) = read_bounded_line(&mut input)? {
        let done = match serde_json::from_str::<Input>(&line) {
            Ok(Input::Width { width }) => {
                session.width = width.clamp(1, 2000);
                None
            }
            Ok(Input::Paste { paste }) => {
                session.quick.paste(&paste);
                None
            }
            Ok(input) => match key_event(&input) {
                Some(key) if key.code == KeyCode::Char('v') && key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(text) = clipboard() {
                        session.quick.paste(&text);
                    }
                    None
                }
                Some(key) => match session.quick.handle(key, session.store, now())? {
                    QuickOutcome::Continue => None,
                    QuickOutcome::Saved(_) => Some(Done::Saved),
                    QuickOutcome::Quit => Some(Done::Closed),
                },
                None => None,
            },
            Err(_) => None,
        };
        write(session, done)?;
        if done.is_some() {
            return Ok(done);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Quick;
    use crate::domain::title::Places;
    use crate::store::Store;
    use crate::theme::Theme;
    use chrono::TimeZone;
    use serde_json::Value;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, 10, 10, 0, 0).single().unwrap()
    }

    fn keys(text: &str) -> String {
        text.chars().map(|c| format!("{}\n", serde_json::json!({"key": "char", "text": c.to_string()}))).collect()
    }

    /// Runs a session over `input`; the cards written and how it ended.
    fn run(store: &Store, places: Places, input: &str, clipboard: Option<&str>) -> (Vec<Value>, Option<Done>) {
        let mut session = Session { quick: Quick { places, ..Quick::default() }, store, theme: Theme::ansi(), width: 60 };
        let mut out = Vec::new();
        let clip = clipboard.map(str::to_string);
        let done = serve(&mut session, input.as_bytes(), &mut out, &now, &|| clip.clone()).unwrap();
        let cards = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        (cards, done)
    }

    fn kitchen() -> Places {
        Places { projects: vec![(1, "Kitchen".into(), None)], ..Places::default() }
    }

    #[test]
    fn first_card_is_written_before_any_input() {
        let store = Store::in_memory().unwrap();
        let (cards, done) = run(&store, Places::default(), "", None);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["text"], "");
        assert_eq!(cards[0]["done"], Value::Null);
        assert_eq!(done, None);
    }

    #[test]
    fn typing_and_enter_saves() {
        let store = Store::in_memory().unwrap();
        let input = keys("Buy milk tomorrow") + "{\"key\":\"Enter\"}\n";
        let (cards, done) = run(&store, Places::default(), &input, None);
        assert_eq!(cards.len(), 1 + 17 + 1);
        assert_eq!(cards.last().unwrap()["done"], "saved");
        assert_eq!(done, Some(Done::Saved));
        assert!(store.all_tasks().unwrap().iter().any(|t| t.title == "Buy milk"));
    }

    #[test]
    fn tab_completes_a_project() {
        let store = Store::in_memory().unwrap();
        let input = keys("+Kit") + "{\"key\":\"Tab\"}\n";
        let (cards, _) = run(&store, kitchen(), &input, None);
        assert_eq!(cards.last().unwrap()["text"], "+Kitchen");
    }

    #[test]
    fn new_name_asks_then_creates() {
        let store = Store::in_memory().unwrap();
        let input = keys("Call +Garden") + "{\"key\":\"Enter\"}\n{\"key\":\"Enter\"}\n";
        let (cards, done) = run(&store, Places::default(), &input, None);
        let asking = &cards[cards.len() - 2];
        assert_eq!(asking["keys"], "Enter creates · Esc back to the line");
        assert_eq!(asking["done"], Value::Null);
        assert_eq!(done, Some(Done::Saved));
        assert!(store.all_tasks().unwrap().iter().any(|t| t.title == "Garden"));
    }

    #[test]
    fn esc_closes_like_the_terminal() {
        let store = Store::in_memory().unwrap();
        let input = keys("x") + "{\"key\":\"Esc\"}\n{\"key\":\"Esc\"}\n";
        let (cards, done) = run(&store, Places::default(), &input, None);
        assert_eq!(cards.len(), 3, "the session ends at the first Esc, as the terminal window does");
        assert_eq!(cards[2]["done"], "closed");
        assert_eq!(done, Some(Done::Closed));
        assert!(store.all_tasks().unwrap().is_empty());
    }

    #[test]
    fn paste_and_ctrl_v() {
        let store = Store::in_memory().unwrap();
        let input = "{\"paste\":\"Pay rent\"}\n".to_string() + &keys(" ") + "{\"key\":\"char\",\"text\":\"v\",\"ctrl\":true}\n";
        let (cards, _) = run(&store, Places::default(), &input, Some("now"));
        assert_eq!(cards[1]["text"], "Pay rent");
        assert_eq!(cards[3]["text"], "Pay rent now");
    }

    #[test]
    fn cursor_counts_utf16_units() {
        let store = Store::in_memory().unwrap();
        let input = keys("é🙂a") + "{\"key\":\"Left\"}\n";
        let (cards, _) = run(&store, Places::default(), &input, None);
        assert_eq!(cards.last().unwrap()["cursor"], 3);
    }

    #[test]
    fn unknown_and_malformed_input_is_ignored() {
        let store = Store::in_memory().unwrap();
        let input = "{\"key\":\"F5\"}\nnot json\n{\"key\":\"char\",\"text\":\"a\"}\n";
        let (cards, done) = run(&store, Places::default(), input, None);
        assert_eq!(cards.len(), 4);
        assert_eq!(cards[3]["text"], "a");
        assert_eq!(done, None);
    }

    #[test]
    fn width_rewraps_the_lines() {
        let store = Store::in_memory().unwrap();
        let (cards, _) = run(&store, Places::default(), "{\"width\":20}\n", None);
        let lines = cards[1]["lines"].as_array().unwrap();
        assert!(lines.len() > 1, "the legend wraps at 20 columns: {lines:?}");
        for line in lines {
            let text: String = line.as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect();
            assert!(text.chars().count() <= 20, "{text:?}");
        }
    }

    #[test]
    fn saved_card_is_written_before_the_session_ends() {
        let store = Store::in_memory().unwrap();
        let input = keys("Tea") + "{\"key\":\"Enter\"}\n" + &keys("more");
        let (cards, done) = run(&store, Places::default(), &input, None);
        assert_eq!(cards.last().unwrap()["done"], "saved", "nothing is read after the saved card");
        assert_eq!(done, Some(Done::Saved));
    }

    #[test]
    fn key_names_map_to_keys() {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let key = |json: &str| key_event(&serde_json::from_str(json).unwrap());
        assert_eq!(key(r#"{"key":"BackTab"}"#).map(|k| k.code), Some(KeyCode::BackTab));
        assert_eq!(key(r#"{"key":"char","text":"W","shift":true}"#).map(|k| (k.code, k.modifiers)), Some((KeyCode::Char('W'), KeyModifiers::SHIFT)));
        assert_eq!(key(r#"{"key":"char","text":""}"#), None);
        assert_eq!(key(r#"{"paste":"x"}"#), None);
    }
}
