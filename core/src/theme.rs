//! Built-in palettes inspired by Arcticons (Day & Night): monochrome chrome with restrained
//! icy semantic colors, in Omarchy's `colors.toml` shape so the terminal and the phone read
//! them identically.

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

/// Arcticons Dark: crisp white linework on pure black, with restrained glacial semantic tints.
const ARCTICONS_DARK_COLORS: &[(&str, &str)] = &[
    ("accent", "#ffffff"),
    ("selection", "#1f2229"),
    ("muted", "#3a3e47"),
    ("background", "#000000"),
    ("dark_background", "#000000"),
    ("darker_background", "#000000"),
    ("lighter_background", "#121316"),
    ("foreground", "#dcdfe4"),
    ("dark_foreground", "#848994"),
    ("light_foreground", "#eef0f4"),
    ("bright_foreground", "#ffffff"),
    ("red", "#c97b84"),
    ("yellow", "#cbb37a"),
    ("orange", "#c79476"),
    ("green", "#82b394"),
    ("cyan", "#74b3b8"),
    ("blue", "#7ba7cc"),
    ("magenta", "#a48ec4"),
    ("brown", "#a68b76"),
    ("bright_red", "#db8f98"),
    ("bright_yellow", "#dcc68f"),
    ("bright_green", "#98c7a9"),
    ("bright_cyan", "#8cc6cb"),
    ("bright_blue", "#94bddf"),
    ("bright_magenta", "#b8a4d6"),
];

/// Arcticons Light: crisp black linework on pure white, with restrained glacial semantic tints.
const ARCTICONS_LIGHT_COLORS: &[(&str, &str)] = &[
    ("accent", "#000000"),
    ("selection", "#e4e7ec"),
    ("muted", "#c5cad3"),
    ("background", "#ffffff"),
    ("dark_background", "#f2f4f7"),
    ("darker_background", "#e5e8ed"),
    ("lighter_background", "#f4f5f7"),
    ("foreground", "#1c1e22"),
    ("dark_foreground", "#5c626e"),
    ("light_foreground", "#343840"),
    ("bright_foreground", "#000000"),
    ("red", "#a63a46"),
    ("yellow", "#7f5d14"),
    ("orange", "#965432"),
    ("green", "#2e6e49"),
    ("cyan", "#236b72"),
    ("blue", "#2c5f8a"),
    ("magenta", "#6b4c8c"),
    ("brown", "#735743"),
    ("bright_red", "#a63a46"),
    ("bright_yellow", "#7f5d14"),
    ("bright_green", "#2e6e49"),
    ("bright_cyan", "#236b72"),
    ("bright_blue", "#2c5f8a"),
    ("bright_magenta", "#6b4c8c"),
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
        assert_eq!(find("nonexistent"), None);
    }
}
