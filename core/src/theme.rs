//! Built-in palettes inspired by Arcticons (Day & Night): strictly monochrome black, white, and
//! neutral greys in Omarchy's `colors.toml` shape so the terminal and the phone read them
//! identically.

use std::collections::BTreeMap;

/// A built-in palette shipped with omatodo; an installed Omarchy theme of the same name wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinTheme {
    pub name: &'static str,
    pub light: bool,
    pub colors: &'static [(&'static str, &'static str)],
}

impl BuiltinTheme {
    /// Every `#rrggbb` color entry, as `colors.toml` writes it.
    pub fn color_map(&self) -> BTreeMap<String, String> {
        self.colors.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
    }

    /// This palette formatted as an Omarchy `colors.toml`.
    pub fn to_toml(&self) -> String {
        let mode = if self.light { "light" } else { "dark" };
        let mut text = format!("mode = \"{mode}\"\n");
        for (key, value) in self.colors {
            text.push_str(&format!("{key} = \"{value}\"\n"));
        }
        text
    }
}

/// Arcticons Dark: crisp white linework on pure black, strictly monochrome.
const ARCTICONS_DARK_COLORS: &[(&str, &str)] = &[
    ("accent", "#ffffff"),
    ("selection", "#222222"),
    ("muted", "#3d3d3d"),
    ("background", "#000000"),
    ("dark_background", "#000000"),
    ("darker_background", "#000000"),
    ("lighter_background", "#121212"),
    ("foreground", "#e0e0e0"),
    ("dark_foreground", "#8a8a8a"),
    ("light_foreground", "#f0f0f0"),
    ("bright_foreground", "#ffffff"),
    ("red", "#ffffff"),
    ("yellow", "#e6e6e6"),
    ("orange", "#d4d4d4"),
    ("green", "#cccccc"),
    ("cyan", "#c0c0c0"),
    ("blue", "#d9d9d9"),
    ("magenta", "#b8b8b8"),
    ("brown", "#a0a0a0"),
    ("bright_red", "#ffffff"),
    ("bright_yellow", "#f2f2f2"),
    ("bright_green", "#e0e0e0"),
    ("bright_cyan", "#d6d6d6"),
    ("bright_blue", "#ebebeb"),
    ("bright_magenta", "#cccccc"),
];

/// Arcticons Light: crisp black linework on pure white, strictly monochrome.
const ARCTICONS_LIGHT_COLORS: &[(&str, &str)] = &[
    ("accent", "#000000"),
    ("selection", "#e5e5e5"),
    ("muted", "#c7c7c7"),
    ("background", "#ffffff"),
    ("dark_background", "#f2f2f2"),
    ("darker_background", "#e6e6e6"),
    ("lighter_background", "#f5f5f5"),
    ("foreground", "#1f1f1f"),
    ("dark_foreground", "#666666"),
    ("light_foreground", "#383838"),
    ("bright_foreground", "#000000"),
    ("red", "#000000"),
    ("yellow", "#262626"),
    ("orange", "#333333"),
    ("green", "#3d3d3d"),
    ("cyan", "#474747"),
    ("blue", "#2e2e2e"),
    ("magenta", "#4f4f4f"),
    ("brown", "#595959"),
    ("bright_red", "#000000"),
    ("bright_yellow", "#1a1a1a"),
    ("bright_green", "#2e2e2e"),
    ("bright_cyan", "#383838"),
    ("bright_blue", "#1f1f1f"),
    ("bright_magenta", "#404040"),
];

const BUILTINS: &[BuiltinTheme] = &[
    BuiltinTheme { name: "arcticons-dark", light: false, colors: ARCTICONS_DARK_COLORS },
    BuiltinTheme { name: "arcticons-light", light: true, colors: ARCTICONS_LIGHT_COLORS },
];

/// Every built-in palette, sorted by name.
pub fn builtins() -> &'static [BuiltinTheme] {
    BUILTINS
}

/// A built-in palette by name.
pub fn find(name: &str) -> Option<&'static BuiltinTheme> {
    BUILTINS.iter().find(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_hex(s: &str) -> bool {
        s.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()))
    }

    #[test]
    fn builtins_have_valid_hex_and_all_omarchy_roles() {
        let required = [
            "accent",
            "selection",
            "muted",
            "background",
            "lighter_background",
            "foreground",
            "dark_foreground",
            "bright_foreground",
            "red",
            "yellow",
            "orange",
            "green",
            "cyan",
            "blue",
            "magenta",
            "brown",
            "bright_blue",
        ];
        assert!(builtins().windows(2).all(|w| w[0].name < w[1].name), "sorted by name");
        for theme in builtins() {
            let map = theme.color_map();
            assert_eq!(map.len(), theme.colors.len(), "{}: no duplicate keys", theme.name);
            for (k, v) in &map {
                assert!(is_hex(v), "{}.{k} = {v:?} must be #rrggbb", theme.name);
            }
            for key in required {
                assert!(map.contains_key(key), "{}: missing {key}", theme.name);
            }
            let toml = theme.to_toml();
            let expected_mode = if theme.light { "mode = \"light\"" } else { "mode = \"dark\"" };
            assert!(toml.starts_with(expected_mode), "{}: mode header", theme.name);
        }
    }

    #[test]
    fn arcticons_day_and_night_pair_present() {
        let dark = find("arcticons-dark").expect("arcticons-dark");
        let light = find("arcticons-light").expect("arcticons-light");
        assert!(!dark.light && light.light);
        assert_eq!(dark.color_map()["background"], "#000000");
        assert_eq!(dark.color_map()["accent"], "#ffffff");
        assert_eq!(light.color_map()["background"], "#ffffff");
        assert_eq!(light.color_map()["accent"], "#000000");
        for theme in [dark, light] {
            for &(key, hex) in theme.colors {
                let rgb = hex.strip_prefix('#').expect("hex prefix");
                assert_eq!(&rgb[0..2], &rgb[2..4], "{}.{key} = {hex} must be monochrome", theme.name);
                assert_eq!(&rgb[2..4], &rgb[4..6], "{}.{key} = {hex} must be monochrome", theme.name);
            }
        }
        assert_eq!(find("nonexistent"), None);
    }
}
