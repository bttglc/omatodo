//! Glyphs. Nerd Font (Font Awesome range, shipped with Omarchy's default font) or plain ASCII.

use crate::config::Icons;
use crate::domain::task::{ListId, Status};

pub fn list(icons: Icons, list: ListId) -> &'static str {
    match (icons, list) {
        (Icons::Nerd, ListId::Inbox) => "\u{f01c}",
        (Icons::Nerd, ListId::Today) => "\u{f005}",
        (Icons::Nerd, ListId::Upcoming) => "\u{f073}",
        (Icons::Nerd, ListId::Anytime) => "\u{f24d}",
        (Icons::Nerd, ListId::Someday) => "\u{f187}",
        (Icons::Nerd, ListId::Logbook) => "\u{f14a}",
        (Icons::Nerd, ListId::Trash) => "\u{f1f8}",
        (Icons::Ascii, ListId::Inbox) => "@",
        (Icons::Ascii, ListId::Today) => "*",
        (Icons::Ascii, ListId::Upcoming) => "#",
        (Icons::Ascii, ListId::Anytime) => "=",
        (Icons::Ascii, ListId::Someday) => "~",
        (Icons::Ascii, ListId::Logbook) => "v",
        (Icons::Ascii, ListId::Trash) => "x",
    }
}

pub fn evening(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f186}",
        Icons::Ascii => ")",
    }
}

pub fn checkbox(icons: Icons, status: Status) -> &'static str {
    match (icons, status) {
        (Icons::Nerd, Status::Open) => "\u{f096}",
        (Icons::Nerd, Status::Completed) => "\u{f046}",
        (Icons::Nerd, Status::Canceled) => "\u{f147}",
        (Icons::Ascii, Status::Open) => "[ ]",
        (Icons::Ascii, Status::Completed) => "[x]",
        (Icons::Ascii, Status::Canceled) => "[-]",
    }
}

pub fn notes(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f0f6}",
        Icons::Ascii => "+",
    }
}

pub fn area(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f1b2}",
        Icons::Ascii => "[&]",
    }
}

/// Project progress: empty, partly done, or all done (drawn as a pie).
pub fn progress(icons: Icons, done: usize, total: usize) -> &'static str {
    let full = total > 0 && done >= total;
    match (icons, done, full) {
        (Icons::Nerd, _, true) => "\u{f058}",
        (Icons::Nerd, 0, _) => "\u{f10c}",
        (Icons::Nerd, _, _) => "\u{f042}",
        (Icons::Ascii, _, true) => "(x)",
        (Icons::Ascii, 0, _) => "( )",
        (Icons::Ascii, _, _) => "(~)",
    }
}

pub fn flag(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f024}",
        Icons::Ascii => "!",
    }
}

pub fn checklist(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f0ae}",
        Icons::Ascii => "=",
    }
}

pub fn bell(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f0f3}",
        Icons::Ascii => "@",
    }
}

pub fn repeat(icons: Icons) -> &'static str {
    match icons {
        Icons::Nerd => "\u{f01e}",
        Icons::Ascii => "R",
    }
}
