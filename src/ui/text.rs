//! Width-aware string helpers (display columns, not bytes or chars).

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub fn width(text: &str) -> usize {
    text.width()
}

/// Cuts `text` to at most `max` columns, ending with "…" when something was cut.
pub fn fit(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for g in text.graphemes(true) {
        let w = g.width();
        if used + w > max - 1 {
            break;
        }
        out.push_str(g);
        used += w;
    }
    out.push('…');
    out
}

/// `a · b · c` in `max` columns: whole parts from the start, so a narrow window loses the last
/// hints rather than half a word (one part too long is cut as usual).
pub fn fit_parts(text: &str, max: usize) -> String {
    let mut shown = String::new();
    for part in text.split(" · ") {
        let next = if shown.is_empty() { part.to_string() } else { format!("{shown} · {part}") };
        if next.width() > max {
            break;
        }
        shown = next;
    }
    if shown.is_empty() { fit(text, max) } else { shown }
}

/// Keeps the last `max` columns of `text` (for input fields whose cursor is at the end).
pub fn tail(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (i, g) in text.grapheme_indices(true).rev() {
        used += g.width();
        if used > max {
            return &text[i + g.len()..];
        }
    }
    text
}

/// Splits `text` into display lines of at most `max` columns, breaking after a space when one
/// is near; returns grapheme index ranges `[start, end)`. An empty text is one empty line.
pub fn wrap(text: &str, max: usize) -> Vec<(usize, usize)> {
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let mut lines = Vec::new();
    let (mut start, mut used, mut last_space) = (0, 0, None);
    let mut i = 0;
    while i < graphemes.len() {
        let w = graphemes[i].width();
        if used + w > max.max(1) && i > start {
            // A space that doesn't fit hangs off the end of this line instead of opening the next.
            let end = if graphemes[i] == " " { i + 1 } else { last_space.filter(|&s| s > start).unwrap_or(i) };
            lines.push((start, end));
            start = end;
            i = i.max(start);
            used = graphemes[start..i].iter().map(|g| g.width()).sum();
            last_space = None;
            continue;
        }
        used += w;
        if graphemes[i] == " " {
            last_space = Some(i + 1);
        }
        i += 1;
    }
    lines.push((start, graphemes.len()));
    lines
}

/// `text` broken into display lines of at most `max` columns (see `wrap`), without the spaces
/// that end a line.
pub fn wrap_text(text: &str, max: usize) -> Vec<String> {
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    wrap(text, max).into_iter().map(|(start, end)| graphemes[start..end].concat().trim_end().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_at_spaces_and_hard_breaks_long_words() {
        assert_eq!(wrap("", 10), [(0, 0)]);
        assert_eq!(wrap("one two three", 8), [(0, 8), (8, 13)], "\"one two \" then \"three\"");
        assert_eq!(wrap("abcdefghij", 4), [(0, 4), (4, 8), (8, 10)]);
        assert_eq!(wrap("abcd efgh", 4), [(0, 5), (5, 9)], "no line made of a lone space");
        assert_eq!(wrap("日本語テキスト", 6), [(0, 3), (3, 6), (6, 7)], "wide characters count double");
    }
}
