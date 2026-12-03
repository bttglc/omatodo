//! Links in notes: finding them, and opening one with the desktop's opener.

use std::process::{Command, Stdio};

/// `http://` and `https://` links in `text`, in order, without trailing punctuation (a closing
/// bracket stays when the link opened one, as in Wikipedia links).
pub fn find(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(start) = ["https://", "http://"].iter().filter_map(|scheme| rest.find(scheme)).min() {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"'))
            .unwrap_or(tail.len());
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

/// Opens an `http://` or `https://` link with `xdg-open` (or `open` on macOS), reaping the child in the background.
pub fn open(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.chars().any(char::is_control) {
        return Err("only http:// and https:// links can be opened".to_string());
    }
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("could not run {opener}"))?;
    let _ = std::thread::Builder::new().name("link-reap".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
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

    #[test]
    fn open_rejects_non_http_schemes_and_control_chars() {
        assert!(open("file:///etc/passwd").is_err());
        assert!(open("javascript:alert(1)").is_err());
        assert!(open("https://example.com/\nfoo").is_err());
    }
}
