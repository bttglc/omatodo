//! Links in notes: finding them, and opening one with the desktop's opener.

use std::process::{Command, Stdio};

/// `http://` and `https://` links in `text`, in order, without trailing punctuation (a closing
/// bracket stays when the link opened one, as in Wikipedia links).
pub fn find(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(start) = ["https://", "http://"].iter().filter_map(|scheme| rest.find(scheme)).min() {
        let tail = &rest[start..];
        let end = tail.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(tail.len());
        let mut url = &tail[..end];
        loop {
            let mut trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
            for (open, close) in [('(', ')'), ('[', ']')] {
                if trimmed.ends_with(close) && trimmed.matches(open).count() < trimmed.matches(close).count() {
                    trimmed = &trimmed[..trimmed.len() - 1];
                }
            }
            if trimmed.len() == url.len() {
                break;
            }
            url = trimmed;
        }
        if url.split_once("://").is_some_and(|(_, host)| !host.is_empty()) {
            links.push(url.to_string());
        }
        rest = &tail[end..];
    }
    links
}

/// Opens a link with `xdg-open` (or `open` on macOS), without waiting for it.
pub fn open(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| format!("could not run {opener}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_urls_without_trailing_punctuation() {
        let text = "See https://example.com/a?b=1, and (http://x.org/y). Also <https://z.io>\nnot a link: http:/broken";
        assert_eq!(find(text), ["https://example.com/a?b=1", "http://x.org/y", "https://z.io"]);
        assert!(find("no links here").is_empty());
        assert_eq!(find("wiki https://en.wikipedia.org/wiki/Rust_(programming_language) end"), ["https://en.wikipedia.org/wiki/Rust_(programming_language)"], "balanced parentheses stay");
    }
}
