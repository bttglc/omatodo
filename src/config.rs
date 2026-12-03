//! Optional user settings in `$XDG_CONFIG_HOME/omatodo/config.toml`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::NaiveTime;

use crate::domain::parse::DateOrder;
use crate::domain::rules::LogbookMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Icons {
    #[default]
    Nerd,
    Ascii,
}

/// Which Omarchy theme omatodo shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    /// Omarchy's current theme (`theme = "omarchy"`).
    #[default]
    Omarchy,
    /// One installed theme (`theme = "<name>"`).
    Named(String),
    /// `light_theme` while the system prefers light, `dark_theme` otherwise (`theme = "system"`).
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub logbook: LogbookMode,
    pub icons: Icons,
    /// The keys for where you are, on the bottom line while nothing else is there.
    pub key_hints: bool,
    /// How numeric dates are typed: `date_format = "DD-MM-YYYY"`.
    pub date_order: DateOrder,
    pub theme: ThemeChoice,
    /// The pair `theme = "system"` switches between (kept while another choice is made).
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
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
            key_hints: true,
            date_order: DateOrder::default(),
            theme: ThemeChoice::Omarchy,
            light_theme: None,
            dark_theme: None,
            holidays: None,
            holiday_prompt: true,
            notify_reminders: true,
            notify_deadlines: true,
            deadline_time: NaiveTime::from_hms_opt(9, 0, 0).expect("valid time"),
        }
    }
}

const HEADER: &str = "# omatodo settings. The settings popup (press , in omatodo) writes this file; editing it by hand works too.\n";

impl Config {
    /// The installed theme to show (`None`: Omarchy's current one); `light` is whether the system
    /// prefers light, used only by the pair. A side of the pair not chosen yet follows Omarchy.
    pub fn shown_theme(&self, light: bool) -> Option<String> {
        match &self.theme {
            ThemeChoice::Omarchy => None,
            ThemeChoice::Named(name) => Some(name.clone()),
            ThemeChoice::System if light => self.light_theme.clone(),
            ThemeChoice::System => self.dark_theme.clone(),
        }
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        let mut config = Config::default();
        for (key, value) in &table {
            let flag = || value.as_bool().ok_or_else(|| format!("`{key}` must be true or false"));
            match key.as_str() {
                "key_hints" => {
                    config.key_hints = flag()?;
                    continue;
                }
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
                ("theme", "omarchy") => config.theme = ThemeChoice::Omarchy,
                ("theme", "system") => config.theme = ThemeChoice::System,
                ("theme", name) => config.theme = ThemeChoice::Named(name.to_string()),
                ("light_theme", name) => config.light_theme = Some(name.to_string()).filter(|n| !n.is_empty()),
                ("dark_theme", name) => config.dark_theme = Some(name.to_string()).filter(|n| !n.is_empty()),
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

    /// Every setting as config.toml spells it, in file order.
    fn entries(&self) -> [(&'static str, toml::Value); 12] {
        let logbook = match self.logbook {
            LogbookMode::Immediately => "immediately",
            LogbookMode::Daily => "daily",
            LogbookMode::Manual => "manual",
        };
        let icons = match self.icons {
            Icons::Nerd => "nerd",
            Icons::Ascii => "ascii",
        };
        let theme = match &self.theme {
            ThemeChoice::Omarchy => "omarchy",
            ThemeChoice::Named(name) => name.as_str(),
            ThemeChoice::System => "system",
        };
        let date_format = match self.date_order {
            DateOrder::YearMonthDay => "YYYY-MM-DD",
            DateOrder::DayMonthYear => "DD-MM-YYYY",
            DateOrder::MonthDayYear => "MM-DD-YYYY",
        };
        [
            ("logbook", logbook.into()),
            ("icons", icons.into()),
            ("key_hints", self.key_hints.into()),
            ("date_format", date_format.into()),
            ("theme", theme.into()),
            ("light_theme", self.light_theme.as_deref().unwrap_or("").into()),
            ("dark_theme", self.dark_theme.as_deref().unwrap_or("").into()),
            ("holidays", self.holidays.as_deref().unwrap_or("none").into()),
            ("holiday_prompt", self.holiday_prompt.into()),
            ("notify_reminders", self.notify_reminders.into()),
            ("notify_deadlines", self.notify_deadlines.into()),
            ("deadline_time", self.deadline_time.format("%H:%M").to_string().into()),
        ]
    }

    /// Every setting, defaults included, so a new file shows what can be changed.
    pub fn to_toml(&self) -> String {
        let mut text = HEADER.to_string();
        for (key, value) in self.entries() {
            text.push_str(&format!("{key} = {value}\n"));
        }
        text
    }

    /// `old` with only the settings that differ from it changed, each on its own line (comments,
    /// blank lines, order and untouched lines stay as they were); settings it lacks are appended.
    /// `None` when that can't be done safely: the result must read back as exactly these settings.
    fn update_text(&self, old: &str) -> Option<String> {
        let before = Config::parse(old).ok()?;
        let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
        let mut changed = false;
        for ((key, value), (_, was)) in self.entries().into_iter().zip(before.entries()) {
            if value == was {
                continue;
            }
            changed = true;
            match lines.iter().position(|line| line_key(line) == Some(key)) {
                Some(i) => lines[i] = with_value(&lines[i], &value)?,
                None => lines.push(format!("{key} = {value}")),
            }
        }
        if !changed {
            return Some(old.to_string());
        }
        let text = lines.join("\n") + "\n";
        (Config::parse(&text).ok()? == *self).then_some(text)
    }

    /// Saves the settings, editing an existing file in place (see `update_text`) and writing via a
    /// unique temporary file synced to disk, so a crash or concurrent save never leaves half a file.
    /// If the existing file can't be edited safely (it doesn't parse, say), it is kept as
    /// `config.toml.bak`, whose path is returned.
    pub fn save(&self, path: &Path) -> std::io::Result<Option<PathBuf>> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        // Resolve symlinks (e.g., dotfile managers) so atomic rename updates the target rather than replacing the link.
        let target = match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            _ => path.to_path_buf(),
        };
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut backup = None;
        let text = match std::fs::read_to_string(&target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.to_toml(),
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                // Non-UTF-8 file: preserve raw bytes as .bak before writing clean TOML.
                let raw = std::fs::read(&target)?;
                let bak = target.with_extension("toml.bak");
                std::fs::write(&bak, raw)?;
                backup = Some(bak);
                self.to_toml()
            }
            Err(e) => return Err(e),
            Ok(old) => match self.update_text(&old) {
                Some(text) => text,
                None => {
                    let bak = target.with_extension("toml.bak");
                    std::fs::write(&bak, &old)?;
                    backup = Some(bak);
                    self.to_toml()
                }
            },
        };
        let dir = target.parent().unwrap_or(Path::new("."));
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".tmp-config-{}-{seq}", std::process::id()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        let write_res = (|| -> std::io::Result<()> {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        drop(file);
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = std::fs::rename(&tmp, &target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        if let Ok(folder) = std::fs::File::open(dir) {
            let _ = folder.sync_all();
        }
        Ok(backup)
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

/// The key a `key = value` line sets (bare or quoted), if it is one.
fn line_key(line: &str) -> Option<&str> {
    let (key, _) = line.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || key.starts_with('#') {
        return None;
    }
    let unquoted = key
        .strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
        .or_else(|| key.strip_prefix('\'').and_then(|k| k.strip_suffix('\'')));
    Some(unquoted.unwrap_or(key))
}

/// `line` with its value replaced and anything after the value (spacing, a comment) kept.
/// `None` for values it can't delimit safely (multi-line strings).
fn with_value(line: &str, value: &toml::Value) -> Option<String> {
    let eq = line.find('=')?;
    let after = &line[eq + 1..];
    let start = eq + 1 + (after.len() - after.trim_start().len());
    let rest = &line[start..];
    let end = if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
        return None;
    } else if let Some(body) = rest.strip_prefix('"') {
        let mut escaped = false;
        let close = body.char_indices().find(|&(_, c)| {
            let closes = !escaped && c == '"';
            escaped = !escaped && c == '\\';
            closes
        })?;
        close.0 + 2
    } else if let Some(body) = rest.strip_prefix('\'') {
        body.find('\'')? + 2
    } else {
        rest.find(|c: char| c.is_whitespace() || c == '#').unwrap_or(rest.len())
    };
    Some(format!("{}{value}{}", &line[..start], &rest[end..]))
}

pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("omatodo/config.toml"))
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
        let (config, warning) = Config::load_from(std::path::Path::new("/nonexistent/omatodo/config.toml"));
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
        assert_eq!((&c.theme, c.holidays.as_deref()), (&ThemeChoice::Omarchy, None));
        assert!(c.holiday_prompt && c.notify_reminders && c.notify_deadlines);
        assert_eq!(c.deadline_time, chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        let c = Config::parse(
            "theme = \"tokyo-night\"\nholidays = \"it\"\nholiday_prompt = false\nnotify_deadlines = false\ndeadline_time = \"07:30\"",
        )
        .unwrap();
        assert_eq!((&c.theme, c.holidays.as_deref()), (&ThemeChoice::Named("tokyo-night".into()), Some("IT")));
        assert!(!c.holiday_prompt && c.notify_reminders && !c.notify_deadlines);
        assert_eq!(c.deadline_time, chrono::NaiveTime::from_hms_opt(7, 30, 0).unwrap());
        assert_eq!(Config::parse("theme = \"omarchy\"\nholidays = \"none\"").unwrap(), Config::default());
        assert!(Config::parse("holiday_prompt = \"yes\"").unwrap_err().contains("true or false"));
        assert!(Config::parse("deadline_time = \"25:00\"").unwrap_err().contains("HH:MM"));
        assert!(Config::parse("holidays = \"Italy\"").unwrap_err().contains("country code"));
    }

    #[test]
    fn theme_choices_round_trip() {
        let c = Config::parse("theme = \"system\"\nlight_theme = \"catppuccin-latte\"\ndark_theme = \"tokyo-night\"").unwrap();
        assert_eq!(c.theme, ThemeChoice::System);
        assert_eq!((c.light_theme.as_deref(), c.dark_theme.as_deref()), (Some("catppuccin-latte"), Some("tokyo-night")));
        assert_eq!(Config::parse(&c.to_toml()), Ok(c));
        assert_eq!(Config::parse("theme = \"rose-pine\"").unwrap().theme, ThemeChoice::Named("rose-pine".into()), "older files read unchanged");
        assert_eq!(Config::parse("light_theme = \"\"").unwrap().light_theme, None);
    }

    #[test]
    fn shown_theme_by_choice_and_preference() {
        let mut c = Config::default();
        assert_eq!(c.shown_theme(true), None, "Omarchy's own");
        c.theme = ThemeChoice::Named("nord".into());
        assert_eq!(c.shown_theme(true).as_deref(), Some("nord"));
        c.theme = ThemeChoice::System;
        (c.light_theme, c.dark_theme) = (Some("latte".into()), Some("night".into()));
        assert_eq!(c.shown_theme(true).as_deref(), Some("latte"));
        assert_eq!(c.shown_theme(false).as_deref(), Some("night"));
        c.dark_theme = None;
        assert_eq!(c.shown_theme(false), None, "a side not chosen yet follows Omarchy");
    }

    #[test]
    fn config_round_trips() {
        let config = Config {
            logbook: LogbookMode::Manual,
            icons: Icons::Ascii,
            key_hints: false,
            date_order: crate::domain::parse::DateOrder::DayMonthYear,
            theme: ThemeChoice::Named("rose-pine".into()),
            light_theme: Some("catppuccin-latte".into()),
            dark_theme: None,
            holidays: Some("IT".into()),
            holiday_prompt: false,
            notify_reminders: false,
            notify_deadlines: true,
            deadline_time: chrono::NaiveTime::from_hms_opt(8, 15, 0).unwrap(),
        };
        assert_eq!(Config::parse(&config.to_toml()), Ok(config.clone()));
        assert_eq!(Config::parse(&Config::default().to_toml()), Ok(Config::default()));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("omatodo/config.toml");
        config.save(&path).unwrap();
        assert_eq!(Config::load_from(&path), (config, None));
    }

    #[test]
    fn config_round_trips_key_hints() {
        assert!(Config::default().key_hints, "on until turned off");
        assert!(Config::default().to_toml().contains("key_hints = true"), "a new file shows it");
        let off = Config::parse("key_hints = false").unwrap();
        assert!(!off.key_hints);
        assert_eq!(Config::parse(&off.to_toml()), Ok(off));
        assert!(Config::parse("key_hints = \"no\"").unwrap_err().contains("true or false"));
    }

    fn day_first_with_ascii() -> &'static str {
        "# my settings\ndate_format = \"DD-MM-YYYY\"   # how I like it\n\n# looks\nicons = \"ascii\"\nholidays = 'it'\n"
    }

    #[test]
    fn saving_keeps_comments_order_and_untouched_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, day_first_with_ascii()).unwrap();
        let (mut config, _) = Config::load_from(&path);
        config.date_order = DateOrder::MonthDayYear;
        config.notify_deadlines = false;
        assert_eq!(config.save(&path).unwrap(), None);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# my settings\ndate_format = \"MM-DD-YYYY\"   # how I like it\n\n# looks\nicons = \"ascii\"\nholidays = 'it'\nnotify_deadlines = false\n",
            "only the changed value moves; a missing non-default setting is appended"
        );
        assert_eq!(Config::load_from(&path), (config, None));
    }

    #[test]
    fn saving_unchanged_settings_leaves_the_file_as_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, day_first_with_ascii()).unwrap();
        let (config, _) = Config::load_from(&path);
        config.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), day_first_with_ascii());
    }

    #[test]
    fn an_unreadable_file_is_kept_as_bak() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# notes I care about\nthis is not = = toml\n").unwrap();
        let (mut config, warning) = Config::load_from(&path);
        assert!(warning.is_some());
        config.icons = Icons::Ascii;
        let backup = config.save(&path).unwrap().expect("the old file is kept");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "# notes I care about\nthis is not = = toml\n");
        assert_eq!(Config::load_from(&path), (config, None));
    }

    #[test]
    fn values_with_quotes_and_hashes_are_replaced_whole() {
        let replaced = |line: &str, value: toml::Value| with_value(line, &value).unwrap();
        assert_eq!(replaced(r#"theme = "my \"dark\" #1"  # favourite"#, "rose-pine".into()), r#"theme = "rose-pine"  # favourite"#);
        assert_eq!(replaced("holidays='it'#note", "FR".into()), r##"holidays="FR"#note"##);
        assert_eq!(replaced("notify_deadlines = true # yes", false.into()), "notify_deadlines = false # yes");
        assert_eq!(with_value(r#"theme = """long""""#, &"x".into()), None, "multi-line strings are left to the safe path");
        assert_eq!(line_key(r#""theme" = "x""#), Some("theme"));
        assert_eq!(line_key("# theme = x"), None);
    }
}
