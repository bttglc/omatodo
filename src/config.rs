//! Optional user settings in `$XDG_CONFIG_HOME/omagtd/config.toml`.

use std::path::{Path, PathBuf};

use chrono::NaiveTime;

use crate::domain::parse::DateOrder;
use crate::domain::rules::LogbookMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Icons {
    #[default]
    Nerd,
    Ascii,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub logbook: LogbookMode,
    pub icons: Icons,
    /// How numeric dates are typed: `date_format = "DD-MM-YYYY"`.
    pub date_order: DateOrder,
    /// An installed Omarchy theme to use instead of following Omarchy's current one.
    pub theme: Option<String>,
    /// Country code whose public holidays are shown (`holidays = "IT"`); none until chosen.
    pub holidays: Option<String>,
    /// Ask about holidays at start while no country is chosen.
    pub holiday_prompt: bool,
    pub notify_reminders: bool,
    /// A daily notification listing deadlines due today or earlier, at `deadline_time`.
    pub notify_deadlines: bool,
    pub deadline_time: NaiveTime,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            logbook: LogbookMode::default(),
            icons: Icons::default(),
            date_order: DateOrder::default(),
            theme: None,
            holidays: None,
            holiday_prompt: true,
            notify_reminders: true,
            notify_deadlines: true,
            deadline_time: NaiveTime::from_hms_opt(9, 0, 0).expect("valid time"),
        }
    }
}

const HEADER: &str = "# omagtd settings. The settings popup (press , in omagtd) writes this file; editing it by hand works too.\n";

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        let mut config = Config::default();
        for (key, value) in &table {
            let flag = || value.as_bool().ok_or_else(|| format!("`{key}` must be true or false"));
            match key.as_str() {
                "holiday_prompt" => {
                    config.holiday_prompt = flag()?;
                    continue;
                }
                "notify_reminders" => {
                    config.notify_reminders = flag()?;
                    continue;
                }
                "notify_deadlines" => {
                    config.notify_deadlines = flag()?;
                    continue;
                }
                _ => {}
            }
            let value = value.as_str().ok_or_else(|| format!("`{key}` must be a string"))?;
            match (key.as_str(), value) {
                ("logbook", "immediately") => config.logbook = LogbookMode::Immediately,
                ("logbook", "daily") => config.logbook = LogbookMode::Daily,
                ("logbook", "manual") => config.logbook = LogbookMode::Manual,
                ("logbook", other) => return Err(format!("logbook must be immediately, daily or manual (got {other:?})")),
                ("icons", "nerd") => config.icons = Icons::Nerd,
                ("icons", "ascii") => config.icons = Icons::Ascii,
                ("icons", other) => return Err(format!("icons must be nerd or ascii (got {other:?})")),
                ("date_format", other) => {
                    config.date_order = match other.to_uppercase().as_str() {
                        "YYYY-MM-DD" => DateOrder::YearMonthDay,
                        "DD-MM-YYYY" => DateOrder::DayMonthYear,
                        "MM-DD-YYYY" => DateOrder::MonthDayYear,
                        _ => return Err(format!("date_format must be YYYY-MM-DD, DD-MM-YYYY or MM-DD-YYYY (got {other:?})")),
                    }
                }
                ("theme", "omarchy") => config.theme = None,
                ("theme", name) => config.theme = Some(name.to_string()),
                ("holidays", "" | "none") => config.holidays = None,
                ("holidays", code) if code.len() == 2 && code.chars().all(|c| c.is_ascii_alphabetic()) => {
                    config.holidays = Some(code.to_ascii_uppercase())
                }
                ("holidays", other) => {
                    return Err(format!("holidays must be a two-letter country code like \"IT\" (got {other:?})"));
                }
                ("deadline_time", time) => {
                    config.deadline_time = NaiveTime::parse_from_str(time, "%H:%M")
                        .map_err(|_| format!("deadline_time must look like HH:MM (got {time:?})"))?
                }
                (other, _) => return Err(format!("unknown setting `{other}`")),
            }
        }
        Ok(config)
    }

    /// Every setting, defaults included, so the file shows what can be changed.
    pub fn to_toml(&self) -> String {
        let logbook = match self.logbook {
            LogbookMode::Immediately => "immediately",
            LogbookMode::Daily => "daily",
            LogbookMode::Manual => "manual",
        };
        let icons = match self.icons {
            Icons::Nerd => "nerd",
            Icons::Ascii => "ascii",
        };
        let date_format = match self.date_order {
            DateOrder::YearMonthDay => "YYYY-MM-DD",
            DateOrder::DayMonthYear => "DD-MM-YYYY",
            DateOrder::MonthDayYear => "MM-DD-YYYY",
        };
        let quoted = |s: &str| toml::Value::String(s.to_string()).to_string();
        format!(
            "{HEADER}logbook = \"{logbook}\"\nicons = \"{icons}\"\ndate_format = \"{date_format}\"\ntheme = {}\n\
             holidays = {}\nholiday_prompt = {}\nnotify_reminders = {}\nnotify_deadlines = {}\ndeadline_time = \"{}\"\n",
            quoted(self.theme.as_deref().unwrap_or("omarchy")),
            quoted(self.holidays.as_deref().unwrap_or("none")),
            self.holiday_prompt,
            self.notify_reminders,
            self.notify_deadlines,
            self.deadline_time.format("%H:%M"),
        )
    }

    /// Writes the settings to `path` via a temporary file, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, self.to_toml())?;
        std::fs::rename(&tmp, path)
    }

    pub fn load() -> (Config, Option<String>) {
        match config_path() {
            Some(path) => Config::load_from(&path),
            None => (Config::default(), None),
        }
    }

    /// A missing file is normal; an invalid one yields defaults plus a warning.
    pub fn load_from(path: &Path) -> (Config, Option<String>) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return (Config::default(), None);
        };
        match Config::parse(&text) {
            Ok(config) => (config, None),
            Err(e) => (Config::default(), Some(format!("{}: {e}", path.display()))),
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("omagtd/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::rules::LogbookMode;

    #[test]
    fn config_defaults_and_parse() {
        let empty = Config::parse("").unwrap();
        assert_eq!((empty.logbook, empty.icons), (LogbookMode::Daily, Icons::Nerd));
        assert_eq!(Config::default(), empty);
        let c = Config::parse("logbook = \"manual\"\nicons = \"ascii\"\n").unwrap();
        assert_eq!((c.logbook, c.icons), (LogbookMode::Manual, Icons::Ascii));
        assert_eq!(Config::parse("logbook = \"immediately\"").unwrap().logbook, LogbookMode::Immediately);
        assert!(Config::parse("logbook = \"weekly\"").unwrap_err().contains("logbook"));
        assert!(Config::parse("icons = 3").is_err());
        assert!(Config::parse("not toml at all =").is_err());
    }

    #[test]
    fn missing_config_file_is_silent_default() {
        let (config, warning) = Config::load_from(std::path::Path::new("/nonexistent/omagtd/config.toml"));
        assert_eq!(config, Config::default());
        assert_eq!(warning, None);
    }

    #[test]
    fn date_format_setting() {
        use crate::domain::parse::DateOrder;
        let order = |text: &str| Config::parse(text).map(|c| c.date_order);
        assert_eq!(order(""), Ok(DateOrder::YearMonthDay));
        assert_eq!(order("date_format = \"DD-MM-YYYY\""), Ok(DateOrder::DayMonthYear));
        assert_eq!(order("date_format = \"mm-dd-yyyy\""), Ok(DateOrder::MonthDayYear));
        assert_eq!(order("date_format = \"YYYY-MM-DD\""), Ok(DateOrder::YearMonthDay));
        assert!(order("date_format = \"DD/MM/YY\"").unwrap_err().contains("DD-MM-YYYY"));
    }

    #[test]
    fn new_settings_parse_with_defaults() {
        let c = Config::default();
        assert_eq!((c.theme.as_deref(), c.holidays.as_deref()), (None, None));
        assert!(c.holiday_prompt && c.notify_reminders && c.notify_deadlines);
        assert_eq!(c.deadline_time, chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        let c = Config::parse(
            "theme = \"tokyo-night\"\nholidays = \"it\"\nholiday_prompt = false\nnotify_deadlines = false\ndeadline_time = \"07:30\"",
        )
        .unwrap();
        assert_eq!((c.theme.as_deref(), c.holidays.as_deref()), (Some("tokyo-night"), Some("IT")));
        assert!(!c.holiday_prompt && c.notify_reminders && !c.notify_deadlines);
        assert_eq!(c.deadline_time, chrono::NaiveTime::from_hms_opt(7, 30, 0).unwrap());
        assert_eq!(Config::parse("theme = \"omarchy\"\nholidays = \"none\"").unwrap(), Config::default());
        assert!(Config::parse("holiday_prompt = \"yes\"").unwrap_err().contains("true or false"));
        assert!(Config::parse("deadline_time = \"25:00\"").unwrap_err().contains("HH:MM"));
        assert!(Config::parse("holidays = \"Italy\"").unwrap_err().contains("country code"));
    }

    #[test]
    fn config_round_trips() {
        let config = Config {
            logbook: LogbookMode::Manual,
            icons: Icons::Ascii,
            date_order: crate::domain::parse::DateOrder::DayMonthYear,
            theme: Some("rose-pine".into()),
            holidays: Some("IT".into()),
            holiday_prompt: false,
            notify_reminders: false,
            notify_deadlines: true,
            deadline_time: chrono::NaiveTime::from_hms_opt(8, 15, 0).unwrap(),
        };
        assert_eq!(Config::parse(&config.to_toml()), Ok(config.clone()));
        assert_eq!(Config::parse(&Config::default().to_toml()), Ok(Config::default()));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("omagtd/config.toml");
        config.save(&path).unwrap();
        assert_eq!(Config::load_from(&path), (config, None));
    }
}
