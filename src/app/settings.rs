//! The settings popup (`,`): its rows, how they read, and how `h`/`l` change them.

use chrono::Duration;

use crate::config::{Config, Icons, ThemeChoice};
use crate::domain::parse::DateOrder;
use crate::domain::rules::LogbookMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Theme,
    /// The pair's light theme (shown while the theme follows the system).
    LightTheme,
    DarkTheme,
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

/// Every row but the pair's, which follow Theme while the theme follows the system.
const ROWS: [Row; 11] = [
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

/// The popup's rows for these settings.
pub fn rows(config: &Config) -> Vec<Row> {
    let mut rows = ROWS.to_vec();
    if config.theme == ThemeChoice::System {
        rows.splice(1..1, [Row::LightTheme, Row::DarkTheme]);
    }
    rows
}

pub fn label(row: Row) -> &'static str {
    match row {
        Row::Theme => "Theme",
        Row::LightTheme => "Light theme",
        Row::DarkTheme => "Dark theme",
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

/// `row`'s value as shown; `light` is whether the system prefers light now.
pub fn value(row: Row, config: &Config, light: bool) -> String {
    let unset = || "None yet".to_string();
    match row {
        Row::Theme => match &config.theme {
            ThemeChoice::Omarchy => "Follow Omarchy".to_string(),
            ThemeChoice::Named(name) => name.clone(),
            ThemeChoice::System => format!("By the system \u{b7} {}", if light { "light" } else { "dark" }),
        },
        Row::LightTheme => config.light_theme.clone().unwrap_or_else(unset),
        Row::DarkTheme => config.dark_theme.clone().unwrap_or_else(unset),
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

/// Changes `row` one step; `themes` are the installed themes (name, whether it is light), and
/// `omarchy_current` Omarchy's current theme (the pair's first dark one when it is dark).
pub fn change(row: Row, config: &mut Config, forward: bool, themes: &[(String, bool)], omarchy_current: Option<&str>) {
    let names: Vec<Option<String>> = themes.iter().map(|(name, _)| Some(name.clone())).collect();
    match row {
        Row::Theme => {
            let mut options = vec![ThemeChoice::Omarchy, ThemeChoice::System];
            options.extend(themes.iter().map(|(name, _)| ThemeChoice::Named(name.clone())));
            config.theme = step(&options, &config.theme, forward);
            if config.theme == ThemeChoice::System {
                let first = |light: bool| themes.iter().find(|(_, l)| *l == light).map(|(name, _)| name.clone());
                let current_dark = omarchy_current.filter(|c| themes.iter().any(|(n, l)| n == c && !l)).map(str::to_string);
                config.light_theme = config.light_theme.take().or_else(|| first(true));
                config.dark_theme = config.dark_theme.take().or(current_dark).or_else(|| first(false));
            }
        }
        Row::LightTheme if !names.is_empty() => config.light_theme = step(&names, &config.light_theme, forward),
        Row::DarkTheme if !names.is_empty() => config.dark_theme = step(&names, &config.dark_theme, forward),
        Row::LightTheme | Row::DarkTheme => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeChoice;

    fn themes() -> Vec<(String, bool)> {
        vec![("latte".into(), true), ("night".into(), false), ("nord".into(), false)]
    }

    #[test]
    fn pair_rows_appear_and_cycle() {
        let mut c = Config::default();
        assert_eq!(rows(&c).len(), 11, "no pair rows while following Omarchy");
        change(Row::Theme, &mut c, true, &themes(), None);
        assert_eq!(c.theme, ThemeChoice::System, "right after Follow Omarchy");
        assert_eq!(rows(&c)[..3], [Row::Theme, Row::LightTheme, Row::DarkTheme]);
        assert_eq!(value(Row::Theme, &c, false), "By the system \u{b7} dark");
        assert_eq!(value(Row::Theme, &c, true), "By the system \u{b7} light");
        change(Row::LightTheme, &mut c, true, &themes(), None);
        assert_eq!(c.light_theme.as_deref(), Some("night"), "any installed theme, in order");
        change(Row::Theme, &mut c, true, &themes(), None);
        assert_eq!(c.theme, ThemeChoice::Named("latte".into()));
        assert_eq!(rows(&c).len(), 11);
        assert_eq!(c.light_theme.as_deref(), Some("night"), "the pair is remembered");
        change(Row::Theme, &mut c, false, &themes(), None);
        change(Row::Theme, &mut c, false, &themes(), None);
        assert_eq!(c.theme, ThemeChoice::Omarchy);
    }

    #[test]
    fn first_pick_fills_by_mode() {
        let mut c = Config::default();
        change(Row::Theme, &mut c, true, &themes(), Some("nord"));
        assert_eq!((c.light_theme.as_deref(), c.dark_theme.as_deref()), (Some("latte"), Some("nord")), "Omarchy's current one when dark");
        let mut c = Config::default();
        change(Row::Theme, &mut c, true, &themes(), Some("latte"));
        assert_eq!(c.dark_theme.as_deref(), Some("night"), "else the first dark one");
    }
}
