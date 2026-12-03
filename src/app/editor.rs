//! Text input: a single-line editor (titles, When prompt, filter) and a multi-line one (notes).
//! Cursor positions count grapheme clusters, so emoji and accented letters move as one unit.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOutcome {
    Continue,
    Submit(String),
    Cancel,
}

/// Text plus a grapheme-indexed cursor, shared by both editors.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Buffer {
    text: String,
    cursor: usize,
}

impl Buffer {
    fn new(text: &str) -> Buffer {
        Buffer { text: text.to_string(), cursor: text.graphemes(true).count() }
    }

    fn len(&self) -> usize {
        self.text.graphemes(true).count()
    }

    fn byte_at(&self, grapheme: usize) -> usize {
        self.text.grapheme_indices(true).nth(grapheme).map_or(self.text.len(), |(i, _)| i)
    }

    fn insert(&mut self, s: &str) {
        let at = self.byte_at(self.cursor);
        self.text.insert_str(at, s);
        self.cursor = self.text[..at + s.len()].graphemes(true).count();
    }

    fn delete_range(&mut self, from: usize, to: usize) {
        let (a, b) = (self.byte_at(from), self.byte_at(to));
        self.text.replace_range(a..b, "");
        self.cursor = from;
    }

    fn backspace(&mut self) {
        if self.cursor > 0 {
            self.delete_range(self.cursor - 1, self.cursor);
        }
    }

    fn delete(&mut self) {
        if self.cursor < self.len() {
            let at = self.cursor;
            self.delete_range(at, at + 1);
        }
    }

    /// Deletes back to the start of the previous word (Ctrl-W).
    fn delete_word(&mut self) {
        let graphemes: Vec<&str> = self.text.graphemes(true).collect();
        let end = self.cursor.min(graphemes.len());
        let mut start = end;
        while start > 0 && graphemes[start - 1].trim().is_empty() {
            start -= 1;
        }
        while start > 0 && !graphemes[start - 1].trim().is_empty() {
            start -= 1;
        }
        self.delete_range(start, end);
    }

    fn zeroize(&mut self) {
        // SAFETY: overwriting UTF-8 buffer bytes with zeros preserves valid UTF-8 (NULs) before clearing.
        let bytes = unsafe { self.text.as_bytes_mut() };
        for b in bytes {
            unsafe { std::ptr::write_volatile(b, 0) };
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        self.text.clear();
        self.cursor = 0;
    }

    /// Shared editing keys; returns false when the key is not an editing key.
    fn edit(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('w') if ctrl => self.delete_word(),
            KeyCode::Char('u') if ctrl => {
                let end = self.cursor;
                self.delete_range(0, end);
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.len(),
            KeyCode::Char(c) if !ctrl => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.len()),
            _ => return false,
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineEditor {
    buffer: Buffer,
}

impl LineEditor {
    pub fn new(initial: &str) -> LineEditor {
        LineEditor { buffer: Buffer::new(initial) }
    }

    pub fn text(&self) -> &str {
        &self.buffer.text
    }

    pub fn cursor(&self) -> usize {
        self.buffer.cursor
    }

    /// Overwrites and clears the buffer (used when leaving secret prompts).
    pub fn zeroize(&mut self) {
        self.buffer.zeroize();
    }

    pub fn before_cursor(&self) -> &str {
        &self.buffer.text[..self.buffer.byte_at(self.buffer.cursor)]
    }

    /// Replaces the text from byte `start` up to the cursor with `text` (Tab completion).
    pub fn replace_before_cursor(&mut self, start: usize, text: &str) {
        let from = self.buffer.text[..start].graphemes(true).count();
        let to = self.buffer.cursor;
        self.buffer.delete_range(from, to);
        self.buffer.insert(text);
    }

    /// Replaces the bytes in `range` with `text` (a did-you-mean name); a cursor at the end stays there.
    pub fn replace_range(&mut self, range: std::ops::Range<usize>, text: &str) {
        let at_end = self.buffer.cursor == self.buffer.len();
        let from = self.buffer.text[..range.start].graphemes(true).count();
        let to = self.buffer.text[..range.end].graphemes(true).count();
        self.buffer.delete_range(from, to);
        self.buffer.insert(text);
        if at_end {
            self.buffer.cursor = self.buffer.len();
        }
    }

    /// Inserts pasted text at the cursor; its lines are joined with spaces.
    pub fn paste(&mut self, text: &str) {
        let line: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        self.buffer.insert(&line.join(" "));
    }

    pub fn handle(&mut self, key: KeyEvent) -> EditOutcome {
        match key.code {
            KeyCode::Enter => EditOutcome::Submit(self.buffer.text.clone()),
            KeyCode::Esc => EditOutcome::Cancel,
            KeyCode::Home => {
                self.buffer.cursor = 0;
                EditOutcome::Continue
            }
            KeyCode::End => {
                self.buffer.cursor = self.buffer.len();
                EditOutcome::Continue
            }
            _ => {
                self.buffer.edit(key);
                EditOutcome::Continue
            }
        }
    }
}

/// Multi-line editor for notes: Enter inserts a newline, Ctrl-S saves, Esc cancels. With unsaved
/// changes the first Esc only arms the cancel, so a stray Esc can't throw a long note away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextArea {
    buffer: Buffer,
    original: String,
    discard_armed: bool,
}

fn normalize_newlines(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

impl TextArea {
    pub fn new(initial: &str) -> TextArea {
        let normalized = normalize_newlines(initial);
        TextArea { buffer: Buffer::new(&normalized), original: normalized, discard_armed: false }
    }

    pub fn text(&self) -> &str {
        &self.buffer.text
    }

    /// Inserts pasted text at the cursor, keeping its line breaks.
    pub fn paste(&mut self, text: &str) {
        self.discard_armed = false;
        self.buffer.insert(&normalize_newlines(text));
    }

    /// Replaces the text (after `$EDITOR`); the cursor goes to the end. Still unsaved.
    pub fn set_text(&mut self, text: &str) {
        let normalized = normalize_newlines(text);
        self.buffer = Buffer::new(&normalized);
        self.discard_armed = false;
    }

    /// True right after an Esc that would discard changes; the next Esc does.
    pub fn discard_armed(&self) -> bool {
        self.discard_armed
    }

    fn line_lengths(&self) -> Vec<usize> {
        self.buffer.text.split('\n').map(|l| l.graphemes(true).count()).collect()
    }

    /// Zero-based (line, column) of the cursor, columns in graphemes.
    pub fn cursor_row_col(&self) -> (usize, usize) {
        let mut remaining = self.buffer.cursor;
        let lengths = self.line_lengths();
        for (row, len) in lengths.iter().enumerate() {
            if remaining <= *len {
                return (row, remaining);
            }
            remaining -= len + 1;
        }
        (lengths.len() - 1, *lengths.last().unwrap_or(&0))
    }

    fn move_to(&mut self, row: usize, col: usize) {
        let lengths = self.line_lengths();
        let row = row.min(lengths.len() - 1);
        let before: usize = lengths[..row].iter().map(|l| l + 1).sum();
        self.buffer.cursor = (before + col.min(lengths[row])).min(self.buffer.len());
    }

    pub fn handle(&mut self, key: KeyEvent) -> EditOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let armed = std::mem::take(&mut self.discard_armed);
        match key.code {
            KeyCode::Char('s') if ctrl => return EditOutcome::Submit(self.buffer.text.clone()),
            KeyCode::Esc if armed || self.buffer.text == self.original => return EditOutcome::Cancel,
            KeyCode::Esc => self.discard_armed = true,
            KeyCode::Enter => self.buffer.insert("\n"),
            KeyCode::Up => {
                let (row, col) = self.cursor_row_col();
                if row > 0 {
                    self.move_to(row - 1, col);
                }
            }
            KeyCode::Down => {
                let (row, col) = self.cursor_row_col();
                self.move_to(row + 1, col);
            }
            KeyCode::Home => {
                let (row, _) = self.cursor_row_col();
                self.move_to(row, 0);
            }
            KeyCode::End => {
                let (row, _) = self.cursor_row_col();
                self.move_to(row, usize::MAX);
            }
            _ => {
                self.buffer.edit(key);
            }
        }
        EditOutcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn press(ed: &mut LineEditor, code: KeyCode) -> EditOutcome {
        ed.handle(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn type_text(ed: &mut LineEditor, text: &str) {
        for c in text.chars() {
            press(ed, KeyCode::Char(c));
        }
    }

    #[test]
    fn editor_handles_multibyte() {
        let mut ed = LineEditor::new("");
        type_text(&mut ed, "naïve 🙂");
        assert_eq!(ed.cursor(), 7);
        press(&mut ed, KeyCode::Left);
        press(&mut ed, KeyCode::Left);
        assert_eq!(ed.cursor(), 5);
        press(&mut ed, KeyCode::Backspace);
        assert_eq!(ed.text(), "naïv 🙂");
        assert_eq!(ed.cursor(), 4);
        assert_eq!(ed.before_cursor(), "naïv");
    }

    #[test]
    fn editor_ctrl_w_deletes_word() {
        let mut ed = LineEditor::new("buy milk now");
        ed.handle(ctrl('w'));
        assert_eq!(ed.text(), "buy milk ");
        ed.handle(ctrl('w'));
        assert_eq!(ed.text(), "buy ");
        ed.handle(ctrl('u'));
        assert_eq!(ed.text(), "");
    }

    #[test]
    fn editor_navigation_keys() {
        let mut ed = LineEditor::new("abc");
        press(&mut ed, KeyCode::Home);
        press(&mut ed, KeyCode::Delete);
        assert_eq!((ed.text(), ed.cursor()), ("bc", 0));
        press(&mut ed, KeyCode::End);
        assert_eq!(ed.cursor(), 2);
        press(&mut ed, KeyCode::Right);
        assert_eq!(ed.cursor(), 2);
        ed.handle(ctrl('a'));
        assert_eq!(ed.cursor(), 0);
        press(&mut ed, KeyCode::Left);
        assert_eq!(ed.cursor(), 0);
    }

    #[test]
    fn editor_submit_and_cancel() {
        let mut ed = LineEditor::new("Pay rent");
        assert_eq!(press(&mut ed, KeyCode::Char('!')), EditOutcome::Continue);
        assert_eq!(press(&mut ed, KeyCode::Enter), EditOutcome::Submit("Pay rent!".to_string()));
        assert_eq!(press(&mut ed, KeyCode::Esc), EditOutcome::Cancel);
    }

    #[test]
    fn textarea_newlines_and_submit() {
        let mut area = TextArea::new("");
        for c in "ab".chars() {
            area.handle(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        area.handle(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        area.handle(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert_eq!(area.cursor_row_col(), (1, 1));
        area.handle(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(area.cursor_row_col(), (0, 1));
        area.handle(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(area.cursor_row_col(), (1, 1));
        assert_eq!(area.handle(ctrl('s')), EditOutcome::Submit("ab\nc".to_string()));
        let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(area.handle(esc), EditOutcome::Continue, "changed text: the first Esc arms");
        assert!(area.discard_armed());
        assert_eq!(area.handle(esc), EditOutcome::Cancel);
    }

    #[test]
    fn textarea_normalizes_crlf_without_panicking() {
        let mut area = TextArea::new("first line\r\nsecond line\r\n");
        assert_eq!(area.text(), "first line\nsecond line\n");
        area.handle(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        area.handle(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        area.handle(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        area.handle(ctrl('w'));
        assert_eq!(area.text(), "first line\nsecond \n");
    }
}
