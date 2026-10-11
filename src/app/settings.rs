//! The settings popup (`,`): its rows, how they read, and how `h`/`l` change them.

use chrono::Duration;

use crate::config::{Config, Icons};
use crate::domain::parse::DateOrder;
use crate::domain::rules::LogbookMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Theme,
    DateFormat,
    Logbook,
    Icons,
    KeyHints,
    Reminders,
    Deadlines,
    DeadlineTime,
    /// Opens the country picker (the app handles it).
    Holidays,
    HolidayPrompt,
    /// Opens Settings › Sync (the app handles it).
    Sync,
}

pub const ROWS: [Row; 11] = [
    Row::Theme,
    Row::DateFormat,
    Row::Logbook,
    Row::Icons,
    Row::KeyHints,
    Row::Reminders,
    Row::Deadlines,
    Row::DeadlineTime,
    Row::Holidays,
    Row::HolidayPrompt,
    Row::Sync,
];

pub fn label(row: Row) -> &'static str {
    match row {
        Row::Theme => "Theme",
        Row::DateFormat => "Date format",
        Row::Logbook => "Move completed to Logbook",
        Row::Icons => "Icons",
        Row::KeyHints => "Key hints at the bottom",
        Row::Reminders => "Reminder notifications",
        Row::Deadlines => "Deadline notifications",
        Row::DeadlineTime => "Deadline notification time",
        Row::Holidays => "Public holidays",
        Row::HolidayPrompt => "Ask about holidays at start",
        Row::Sync => "Sync",
    }
}

fn on_off(on: bool) -> String {
    if on { "On".to_string() } else { "Off".to_string() }
}

pub fn value(row: Row, config: &Config) -> String {
    match row {
        Row::Theme => config.theme.clone().unwrap_or_else(|| "Follow Omarchy".to_string()),
        Row::DateFormat => match config.date_order {
            DateOrder::YearMonthDay => "YYYY-MM-DD",
            DateOrder::DayMonthYear => "DD-MM-YYYY",
            DateOrder::MonthDayYear => "MM-DD-YYYY",
        }
        .to_string(),
        Row::Logbook => match config.logbook {
            LogbookMode::Immediately => "Immediately",
            LogbookMode::Daily => "Daily",
            LogbookMode::Manual => "Manually (L)",
        }
        .to_string(),
        Row::Icons => match config.icons {
            Icons::Nerd => "Nerd Font",
            Icons::Ascii => "ASCII",
        }
        .to_string(),
        Row::KeyHints => on_off(config.key_hints),
        Row::Reminders => on_off(config.notify_reminders),
        Row::Deadlines => on_off(config.notify_deadlines),
        Row::DeadlineTime => config.deadline_time.format("%H:%M").to_string(),
        Row::Holidays => config.holidays.clone().unwrap_or_else(|| "None".to_string()),
        Row::HolidayPrompt => on_off(config.holiday_prompt),
        // Shown by the pop-up (sync state isn't in the config).
        Row::Sync => String::new(),
    }
}

/// The next (or previous) item of `options` after `current`, wrapping around.
fn step<T: PartialEq + Clone>(options: &[T], current: &T, forward: bool) -> T {
    let i = options.iter().position(|o| o == current).unwrap_or(0);
    let n = options.len();
    options[if forward { (i + 1) % n } else { (i + n - 1) % n }].clone()
}

/// Changes `row` one step; `themes` are the installed theme names.
pub fn change(row: Row, config: &mut Config, forward: bool, themes: &[String]) {
    match row {
        Row::Theme => {
            let mut options = vec![None];
            options.extend(themes.iter().cloned().map(Some));
            config.theme = step(&options, &config.theme, forward);
        }
        Row::DateFormat => {
            let options = [DateOrder::YearMonthDay, DateOrder::DayMonthYear, DateOrder::MonthDayYear];
            config.date_order = step(&options, &config.date_order, forward);
        }
        Row::Logbook => {
            let options = [LogbookMode::Immediately, LogbookMode::Daily, LogbookMode::Manual];
            config.logbook = step(&options, &config.logbook, forward);
        }
        Row::Icons => config.icons = step(&[Icons::Nerd, Icons::Ascii], &config.icons, forward),
        Row::KeyHints => config.key_hints = !config.key_hints,
        Row::Reminders => config.notify_reminders = !config.notify_reminders,
        Row::Deadlines => config.notify_deadlines = !config.notify_deadlines,
        Row::DeadlineTime => {
            let half_hour = Duration::minutes(if forward { 30 } else { -30 });
            config.deadline_time = config.deadline_time.overflowing_add_signed(half_hour).0;
        }
        Row::Holidays => {}
        Row::HolidayPrompt => config.holiday_prompt = !config.holiday_prompt,
        Row::Sync => {}
    }
}
