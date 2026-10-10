//! Optional user settings in `$XDG_CONFIG_HOME/omagtd/config.toml`.

use std::path::{Path, PathBuf};

use crate::domain::parse::DateOrder;
use crate::domain::rules::LogbookMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Icons {
    #[default]
    Nerd,
    Ascii,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Config {
    pub logbook: LogbookMode,
    pub icons: Icons,
    /// How numeric dates are typed: `date_format = "DD-MM-YYYY"`.
    pub date_order: DateOrder,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        let mut config = Config::default();
        for (key, value) in &table {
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
                (other, _) => return Err(format!("unknown setting `{other}`")),
            }
        }
        Ok(config)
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
}
