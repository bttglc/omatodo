//! Colors from the active Omarchy theme (`colors.toml`), with ANSI fallbacks so omatodo also
//! looks right in any terminal. The background is never painted.

pub mod scheme;
pub mod watch;

use std::io::Read;
use std::path::{Path, PathBuf};

use ratatui::style::Color;

use crate::domain::task::ListId;

/// Maximum bytes read from a theme file (`colors.toml` / `theme.name`).
const MAX_THEME_FILE_BYTES: u64 = 64 * 1024;

fn read_bounded_string(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    file.take(MAX_THEME_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_THEME_FILE_BYTES {
        return Err("theme file exceeds size limit".to_string());
    }
    String::from_utf8(buf).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Body text.
    pub fg: Color,
    /// Borders and separators.
    pub muted: Color,
    /// Secondary text: dates, counts, completed items.
    pub dim: Color,
    /// Headings and the selected row's text.
    pub bright: Color,
    pub accent: Color,
    /// Selected-row background; `None` means use reversed video.
    pub selection: Option<Color>,
    pub red: Color,
    pub yellow: Color,
    pub green: Color,
    pub cyan: Color,
    pub blue: Color,
    pub magenta: Color,
    pub brown: Color,
    pub bright_blue: Color,
    /// True when colors came from an Omarchy theme file.
    pub from_omarchy: bool,
}

impl Theme {
    pub fn ansi() -> Theme {
        Theme {
            fg: Color::Reset,
            muted: Color::DarkGray,
            dim: Color::DarkGray,
            bright: Color::White,
            accent: Color::Blue,
            selection: None,
            red: Color::Red,
            yellow: Color::Yellow,
            green: Color::Green,
            cyan: Color::Cyan,
            blue: Color::Blue,
            magenta: Color::Magenta,
            brown: Color::Yellow,
            bright_blue: Color::LightBlue,
            from_omarchy: false,
        }
    }

    /// Parses Omarchy's `colors.toml`. Missing or invalid keys fall back to ANSI one by one.
    pub fn parse(text: &str) -> Result<Theme, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
        let hex = |key: &str| table.get(key).and_then(|v| v.as_str()).and_then(parse_hex);
        let ansi = Theme::ansi();
        Ok(Theme {
            fg: hex("foreground").unwrap_or(ansi.fg),
            muted: hex("muted").unwrap_or(ansi.muted),
            dim: hex("dark_foreground").unwrap_or(ansi.dim),
            bright: hex("bright_foreground").unwrap_or(ansi.bright),
            accent: hex("accent").unwrap_or(ansi.accent),
            selection: hex("selection"),
            red: hex("red").unwrap_or(ansi.red),
            yellow: hex("yellow").unwrap_or(ansi.yellow),
            green: hex("green").unwrap_or(ansi.green),
            cyan: hex("cyan").unwrap_or(ansi.cyan),
            blue: hex("blue").unwrap_or(ansi.blue),
            magenta: hex("magenta").unwrap_or(ansi.magenta),
            brown: hex("brown").or_else(|| hex("orange")).unwrap_or(ansi.brown),
            bright_blue: hex("bright_blue").unwrap_or(ansi.bright_blue),
            from_omarchy: true,
        })
    }

    /// Loads the active Omarchy theme; returns ANSI colors and a warning when that is impossible.
    pub fn load() -> (Theme, Option<String>) {
        Theme::load_from(&theme_path_candidates(), on_omarchy())
    }

    /// Off Omarchy, terminal colors are the normal look, so a missing theme is only worth a
    /// warning on Omarchy itself.
    pub fn load_from(candidates: &[PathBuf], on_omarchy: bool) -> (Theme, Option<String>) {
        let Some(path) = candidates.iter().find(|p| p.is_file()) else {
            let warning = on_omarchy.then(|| "No Omarchy theme found; using terminal colors".to_string());
            return (Theme::ansi(), warning);
        };
        match read_bounded_string(path).and_then(|t| Theme::parse(&t)) {
            Ok(theme) => (theme, None),
            Err(e) => (Theme::ansi(), Some(format!("Could not read {}: {e}", display(path)))),
        }
    }

    /// The theme to show: Omarchy's current one (`None`), or a named installed theme.
    pub fn load_choice(choice: Option<&str>) -> (Theme, Option<String>) {
        Theme::load_choice_in(choice, &theme_roots())
    }

    pub fn load_choice_in(choice: Option<&str>, roots: &[PathBuf]) -> (Theme, Option<String>) {
        let Some(name) = choice else { return Theme::load() };
        if let Some((_, path)) = installed_themes_in(roots).into_iter().find(|(n, _)| n == name) {
            return Theme::load_from(&[path], true);
        }
        if let Some(builtin) = omatodo_core::theme::find(name) {
            return match Theme::parse(&builtin.to_toml()) {
                Ok(theme) => (theme, None),
                Err(e) => (Theme::ansi(), Some(format!("Could not read built-in theme {name}: {e}"))),
            };
        }
        let (theme, _) = Theme::load();
        (theme, Some(format!("Theme \u{201c}{name}\u{201d} is not installed; following Omarchy")))
    }

}

fn display(path: &Path) -> String {
    path.display().to_string()
}

fn parse_hex(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color::Rgb(byte(0)?, byte(2)?, byte(4)?))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Omarchy sets `OMARCHY_PATH` in the session and installs itself to `~/.local/share/omarchy`.
fn on_omarchy() -> bool {
    std::env::var_os("OMARCHY_PATH").is_some() || home().is_some_and(|h| h.join(".local/share/omarchy").is_dir())
}

/// Directories Omarchy keeps the active theme in, newest layout first.
pub fn theme_dir_candidates() -> Vec<PathBuf> {
    home()
        .map(|h| vec![h.join(".local/state/omarchy/current/theme"), h.join(".config/omarchy/current/theme")])
        .unwrap_or_default()
}

/// Where installed Omarchy themes live: the user's own first, then Omarchy's.
fn theme_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(h) = home() {
        roots.push(h.join(".config/omarchy/themes"));
        roots.push(h.join(".local/share/omarchy/themes"));
    }
    if let Some(omarchy) = std::env::var_os("OMARCHY_PATH") {
        roots.push(PathBuf::from(omarchy).join("themes"));
    }
    roots.push(PathBuf::from("/usr/share/omarchy/themes"));
    roots
}

/// Every installed theme's colors as written, and the theme omatodo shows now (`choice`, else
/// Omarchy's current one), for other devices (the phone) to use exactly.
pub fn palettes(choice: Option<&str>) -> crate::sync::format::ThemeFile {
    palettes_in(choice, &theme_roots(), &theme_dir_candidates())
}

pub fn palettes_in(choice: Option<&str>, roots: &[PathBuf], current_dirs: &[PathBuf]) -> crate::sync::format::ThemeFile {
    let mut palettes = std::collections::BTreeMap::new();
    for (name, path) in installed_themes_in(roots) {
        if let Some(colors) = colors_as_written(&path) {
            palettes.insert(name, colors);
        }
    }
    let omarchy_current = current_dirs.iter().find(|d| d.is_dir());
    let current = match choice {
        Some(name) => Some(name.to_string()),
        None => omarchy_current.and_then(|dir| current_name(dir)),
    };
    // Omarchy keeps a copy of the current theme's files; it counts even when not installed here.
    if choice.is_none()
        && let (Some(name), Some(colors)) = (&current, omarchy_current.and_then(|d| colors_as_written(&d.join("colors.toml"))))
    {
        palettes.entry(name.clone()).or_insert(colors);
    }
    if let Some(name) = choice
        && let Some(builtin) = omatodo_core::theme::find(name)
    {
        palettes.entry(name.to_string()).or_insert_with(|| builtin.color_map());
    }
    let current = current.filter(|name| palettes.contains_key(name));
    crate::sync::format::ThemeFile { version: crate::sync::format::VERSION, current, palettes }
}

/// A `colors.toml`'s colors, exactly as written (`#rrggbb` values only).
fn colors_as_written(path: &Path) -> Option<std::collections::BTreeMap<String, String>> {
    let table: toml::Table = read_bounded_string(path).ok()?.parse().ok()?;
    Some(
        table
            .into_iter()
            .filter_map(|(key, value)| {
                let text = value.as_str()?.to_string();
                parse_hex(&text).map(|_| (key, text))
            })
            .collect(),
    )
}

/// The current theme's name: Omarchy writes it next to the theme folder (`theme.name`); older
/// layouts link the folder to the installed theme.
fn current_name(dir: &Path) -> Option<String> {
    let named = dir.parent().and_then(|p| read_bounded_string(&p.join("theme.name")).ok());
    let linked = || std::fs::read_link(dir).ok()?.file_name().map(|n| n.to_string_lossy().into_owned());
    named.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).or_else(linked)
}

/// Whether a theme is light: its `mode` says so (Omarchy's themes do), else its background is light.
pub fn mode_is_light(colors_toml: &Path) -> bool {
    let Some(table) = read_bounded_string(colors_toml).ok().and_then(|t| t.parse::<toml::Table>().ok()) else {
        return false;
    };
    if let Some(mode) = table.get("mode").and_then(|m| m.as_str()) {
        return mode == "light";
    }
    let Some(Color::Rgb(r, g, b)) = table.get("background").and_then(|v| v.as_str()).and_then(parse_hex) else {
        return false;
    };
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) > 0.5
}

/// Available themes (installed Omarchy themes plus built-in themes) with whether each is light.
/// An installed theme overrides a built-in theme of the same name.
pub fn installed_with_modes() -> Vec<(String, bool)> {
    installed_with_modes_in(&theme_roots())
}

pub fn installed_with_modes_in(roots: &[PathBuf]) -> Vec<(String, bool)> {
    let mut themes: Vec<(String, bool)> = installed_themes_in(roots).into_iter().map(|(name, path)| (name, mode_is_light(&path))).collect();
    for builtin in omatodo_core::theme::builtins() {
        if !themes.iter().any(|(n, _)| n == builtin.name) {
            themes.push((builtin.name.to_string(), builtin.light));
        }
    }
    themes.sort_by(|a, b| a.0.cmp(&b.0));
    themes
}

/// Omarchy's current theme's name, if it can be told.
pub fn omarchy_current_name() -> Option<String> {
    theme_dir_candidates().into_iter().find(|d| d.is_dir()).and_then(|dir| current_name(&dir))
}

/// Installed Omarchy themes (name, colors.toml), sorted by name.
pub fn installed_themes() -> Vec<(String, PathBuf)> {
    installed_themes_in(&theme_roots())
}

/// Themes under `roots` that have a `colors.toml`; an earlier root wins for a repeated name.
pub fn installed_themes_in(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut themes: Vec<(String, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let colors = entry.path().join("colors.toml");
            let name = entry.file_name().to_string_lossy().into_owned();
            if colors.is_file() && !themes.iter().any(|(n, _)| *n == name) {
                themes.push((name, colors));
            }
        }
    }
    themes.sort_by(|a, b| a.0.cmp(&b.0));
    themes
}

pub fn theme_path_candidates() -> Vec<PathBuf> {
    theme_dir_candidates().into_iter().map(|d| d.join("colors.toml")).collect()
}

/// List colors: blue Inbox, yellow Today, red Upcoming, teal Anytime, tan Someday, green Logbook.
pub fn list_color(theme: &Theme, list: ListId) -> Color {
    match list {
        ListId::Inbox => theme.blue,
        ListId::Today => theme.yellow,
        ListId::Upcoming => theme.red,
        ListId::Anytime => theme.cyan,
        ListId::Someday => theme.brown,
        ListId::Logbook => theme.green,
        ListId::Trash => theme.dim,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_from_colors() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        assert!(mode_is_light(&write("latte.toml", &fixture("catppuccin-latte"))));
        assert!(!mode_is_light(&write("night.toml", &fixture("tokyo-night"))));
        assert!(mode_is_light(&write("marked.toml", "mode = \"light\"\nbackground = \"#000000\"\n")), "the theme's word wins");
        assert!(mode_is_light(&write("bright.toml", "background = \"#f0f0f0\"\n")), "else its background");
        assert!(!mode_is_light(&write("plain.toml", "accent = \"#123456\"\n")));
    }
    use crate::domain::task::ListId;
    use ratatui::style::Color;
    use std::path::PathBuf;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/{name}.toml", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn palettes_carry_every_installed_theme_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let roots = [dir.path().join("themes")];
        for (name, fixture_name) in [("tokyo-night", "tokyo-night"), ("catppuccin-latte", "catppuccin-latte")] {
            std::fs::create_dir_all(roots[0].join(name)).unwrap();
            std::fs::write(roots[0].join(name).join("colors.toml"), fixture(fixture_name)).unwrap();
        }
        let current = dir.path().join("state/current");
        std::fs::create_dir_all(current.join("theme")).unwrap();
        std::fs::write(current.join("theme.name"), "tokyo-night\n").unwrap();
        let file = palettes_in(None, &roots, &[current.join("theme")]);
        assert_eq!(file.current.as_deref(), Some("tokyo-night"));
        assert_eq!(file.palettes.keys().collect::<Vec<_>>(), ["catppuccin-latte", "tokyo-night"]);
        let tokyo = &file.palettes["tokyo-night"];
        assert_eq!(tokyo["accent"], "#7aa2f7", "as written in colors.toml");
        assert_eq!(tokyo["background"].len(), 7);
        assert_eq!(palettes_in(Some("catppuccin-latte"), &roots, &[current.join("theme")]).current.as_deref(), Some("catppuccin-latte"), "omatodo's own choice wins");
    }

    #[test]
    fn parses_tokyo_night() {
        let theme = Theme::parse(&fixture("tokyo-night")).unwrap();
        assert!(theme.from_omarchy);
        assert_eq!(theme.accent, Color::Rgb(0x7a, 0xa2, 0xf7));
        assert_eq!(theme.selection, Some(Color::Rgb(0x29, 0x2e, 0x42)));
        assert_eq!(theme.fg, Color::Rgb(0xa9, 0xb1, 0xd6));
        assert_eq!(theme.dim, Color::Rgb(0x56, 0x5f, 0x89));
        assert_eq!(theme.brown, Color::Rgb(0x75, 0x49, 0x3d));
    }

    #[test]
    fn parses_light_theme() {
        let theme = Theme::parse(&fixture("catppuccin-latte")).unwrap();
        assert_eq!(theme.accent, Color::Rgb(0x1e, 0x66, 0xf5));
        assert_eq!(theme.selection, Some(Color::Rgb(0xcc, 0xd0, 0xda)));
    }

    #[test]
    fn partial_and_invalid_theme_falls_back_per_key() {
        let theme = Theme::parse("accent = \"#zzz\"\nblue = \"#112233\"\n").unwrap();
        let ansi = Theme::ansi();
        assert_eq!(theme.accent, ansi.accent);
        assert_eq!(theme.blue, Color::Rgb(0x11, 0x22, 0x33));
        assert_eq!(theme.red, ansi.red);
        assert_eq!(theme.selection, None);
        assert!(theme.from_omarchy);
    }

    #[test]
    fn unparsable_file_is_an_error() {
        assert!(Theme::parse("accent = = nope").is_err());
    }

    #[test]
    fn missing_file_gives_ansi_and_warning() {
        let (theme, warning) = Theme::load_from(&[PathBuf::from("/nonexistent/omarchy/colors.toml")], true);
        assert_eq!(theme, Theme::ansi());
        assert!(!theme.from_omarchy);
        assert!(warning.unwrap().contains("No Omarchy theme"));
    }

    #[test]
    fn missing_theme_is_quiet_off_omarchy() {
        let (theme, warning) = Theme::load_from(&[PathBuf::from("/nonexistent/omarchy/colors.toml")], false);
        assert_eq!(theme, Theme::ansi());
        assert_eq!(warning, None, "terminal colors are the normal look elsewhere");
    }

    #[test]
    fn half_written_file_falls_back_with_warning() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("colors.toml");
        std::fs::write(&path, "accent = \"#7aa2").unwrap();
        let (theme, warning) = Theme::load_from(&[path], true);
        assert!(!theme.from_omarchy);
        assert!(warning.is_some());
    }

    #[test]
    fn list_colors_follow_theme() {
        let theme = Theme::parse(&fixture("tokyo-night")).unwrap();
        assert_eq!(list_color(&theme, ListId::Inbox), theme.blue);
        assert_eq!(list_color(&theme, ListId::Today), theme.yellow);
        assert_eq!(list_color(&theme, ListId::Upcoming), theme.red);
        assert_eq!(list_color(&theme, ListId::Anytime), theme.cyan);
        assert_eq!(list_color(&theme, ListId::Someday), theme.brown);
        assert_eq!(list_color(&theme, ListId::Logbook), theme.green);
        assert_eq!(list_color(&theme, ListId::Trash), theme.dim);
    }

    #[test]
    fn installed_themes_and_a_forced_choice() {
        let user = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        for (root, name, file) in [(&user, "tokyo-night", "tokyo-night"), (&system, "catppuccin-latte", "catppuccin-latte"), (&system, "tokyo-night", "catppuccin-latte")] {
            let dir = root.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("colors.toml"), fixture(file)).unwrap();
        }
        std::fs::create_dir_all(system.path().join("no-colors")).unwrap();
        let roots = [user.path().to_path_buf(), system.path().to_path_buf()];
        let names: Vec<String> = installed_themes_in(&roots).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["catppuccin-latte", "tokyo-night"], "sorted, deduplicated, only themes with colors");
        let (forced, warning) = Theme::load_choice_in(Some("tokyo-night"), &roots);
        assert_eq!((forced, warning), (Theme::parse(&fixture("tokyo-night")).unwrap(), None), "the user's copy wins");
        let (_, warning) = Theme::load_choice_in(Some("gone"), &roots);
        assert!(warning.unwrap().contains("gone"));
    }

    #[test]
    fn builtin_arcticons_loads_and_installed_wins() {
        let (dark, warning) = Theme::load_choice_in(Some("arcticons-dark"), &[]);
        assert_eq!(warning, None);
        assert!(dark.from_omarchy);
        assert_eq!(dark.accent, Color::Rgb(0xff, 0xff, 0xff));
        assert_eq!(dark.blue, Color::Rgb(0x7b, 0xa7, 0xcc));

        let (light, warning) = Theme::load_choice_in(Some("arcticons-light"), &[]);
        assert_eq!(warning, None);
        assert_eq!(light.accent, Color::Rgb(0x00, 0x00, 0x00));
        assert_eq!(light.blue, Color::Rgb(0x2c, 0x5f, 0x8a));

        // Installed Omarchy theme of the same name wins over the built-in.
        let dir = tempfile::tempdir().unwrap();
        let override_dir = dir.path().join("arcticons-dark");
        std::fs::create_dir_all(&override_dir).unwrap();
        std::fs::write(override_dir.join("colors.toml"), "mode = \"light\"\naccent = \"#123456\"\n").unwrap();
        let roots = [dir.path().to_path_buf()];
        let (overridden, warning) = Theme::load_choice_in(Some("arcticons-dark"), &roots);
        assert_eq!(warning, None);
        assert_eq!(overridden.accent, Color::Rgb(0x12, 0x34, 0x56));
        assert_eq!(
            installed_with_modes_in(&roots),
            vec![("arcticons-dark".into(), true), ("arcticons-light".into(), true)],
            "deduplicated, sorted, installed mode wins"
        );

        let file = palettes_in(Some("arcticons-dark"), &[], &[]);
        assert_eq!(file.current.as_deref(), Some("arcticons-dark"));
        assert_eq!(file.palettes["arcticons-dark"]["accent"], "#ffffff");
    }
}
