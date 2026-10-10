//! `+Project` and `%Area` markers in a new to-do's title: `Buy paint +Kitchen %Home tomorrow`.
//! Markers are resolved over the whole line before any date is read, so their order doesn't
//! matter; a marker that matches nothing stays in the title as plain text.

use super::task::{Kind, Status};
use super::world::World;

/// The projects and areas a marker can name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// (id, title, area) of open projects.
    pub projects: Vec<(i64, String, Option<i64>)>,
    /// (id, title) of areas.
    pub areas: Vec<(i64, String)>,
}

impl Places {
    pub fn from_world(world: &World) -> Places {
        Places {
            projects: world
                .tasks
                .iter()
                .filter(|t| t.kind == Kind::Project && t.status == Status::Open && !t.trashed)
                .map(|t| (t.id, t.title.clone(), t.area))
                .collect(),
            areas: world.areas.iter().map(|a| (a.id, a.title.clone())).collect(),
        }
    }
}

/// Where the markers send the new to-do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    None,
    Project(i64),
    Area(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// The line without its resolved markers (a trailing date is still in it).
    pub title: String,
    pub target: Target,
    /// Why a marker stayed text, or which marker gave way.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkerKind {
    Project,
    Area,
}

impl MarkerKind {
    fn sigil(self) -> char {
        match self {
            MarkerKind::Project => '+',
            MarkerKind::Area => '%',
        }
    }

    fn noun(self) -> &'static str {
        match self {
            MarkerKind::Project => "project",
            MarkerKind::Area => "area",
        }
    }
}

/// `+rest` or `%rest` (rest may be empty).
fn split_marker(word: &str) -> Option<(MarkerKind, &str)> {
    if let Some(rest) = word.strip_prefix('+') {
        Some((MarkerKind::Project, rest))
    } else {
        word.strip_prefix('%').map(|rest| (MarkerKind::Area, rest))
    }
}

/// (id, name) of what a marker of `kind` can name, sorted by name.
fn names(kind: MarkerKind, places: &Places) -> Vec<(i64, &str)> {
    let mut names: Vec<(i64, &str)> = match kind {
        MarkerKind::Project => places.projects.iter().map(|(id, name, _)| (*id, name.as_str())).collect(),
        MarkerKind::Area => places.areas.iter().map(|(id, name)| (*id, name.as_str())).collect(),
    };
    names.sort_by_key(|(id, name)| (name.to_lowercase(), *id));
    names
}

/// Resolves the markers of `line`: the longest run of words naming a project or area exactly
/// (ignoring case), else a unique prefix of the marker word. The last marker of a kind wins; a
/// project wins over an area.
pub fn resolve(line: &str, places: &Places) -> Parsed {
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    let (mut project, mut area) = (None, None);
    let mut notes = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let Some((kind, first)) = split_marker(words[i]).filter(|(_, rest)| !rest.is_empty()) else {
            kept.push(words[i]);
            i += 1;
            continue;
        };
        let names = names(kind, places);
        let exact = (1..=words.len() - i).rev().find_map(|span| {
            let phrase = std::iter::once(first).chain(words[i + 1..i + span].iter().copied()).collect::<Vec<_>>().join(" ");
            let phrase = phrase.to_lowercase();
            names.iter().find(|(_, name)| name.to_lowercase() == phrase).map(|(id, _)| (*id, span))
        });
        let found = exact.or_else(|| {
            let prefix = first.to_lowercase();
            let hits: Vec<&(i64, &str)> = names.iter().filter(|(_, name)| name.to_lowercase().starts_with(&prefix)).collect();
            match hits.as_slice() {
                [(id, _)] => Some((*id, 1)),
                [] => {
                    notes.push(format!("no {} \"{first}\"", kind.noun()));
                    None
                }
                many => {
                    let list: Vec<&str> = many.iter().map(|(_, name)| *name).collect();
                    notes.push(format!("\"{}\" matches {}", words[i], list.join(", ")));
                    None
                }
            }
        });
        match found {
            Some((id, span)) => {
                match kind {
                    MarkerKind::Project => project = Some(id),
                    MarkerKind::Area => area = Some(id),
                }
                i += span;
            }
            None => {
                kept.push(words[i]);
                i += 1;
            }
        }
    }
    let area_name = |id: i64| places.areas.iter().find(|(a, _)| *a == id).map_or("", |(_, name)| name.as_str());
    let target = match (project, area) {
        (Some(p), wanted) => {
            if let (Some(wanted), Some((_, name, own))) = (wanted, places.projects.iter().find(|(id, _, _)| *id == p))
                && *own != Some(wanted)
            {
                notes.push(match own {
                    Some(own) => format!("{name} is in {}", area_name(*own)),
                    None => format!("{name} has no area"),
                });
            }
            Target::Project(p)
        }
        (None, Some(a)) => Target::Area(a),
        (None, None) => Target::None,
    };
    Parsed { title: kept.join(" "), target, notes }
}

/// Marker words that complete `word` (`+ki` → `+Kids party`, `+Kitchen`), sorted by name.
pub fn completions(word: &str, places: &Places) -> Vec<String> {
    let Some((kind, prefix)) = split_marker(word) else { return Vec::new() };
    let prefix = prefix.to_lowercase();
    names(kind, places)
        .into_iter()
        .filter(|(_, name)| name.to_lowercase().starts_with(&prefix))
        .map(|(_, name)| format!("{}{name}", kind.sigil()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places {
            projects: vec![
                (1, "Kitchen".into(), Some(10)),
                (2, "Kids party".into(), None),
                (3, "Home improvement".into(), Some(10)),
                (4, "Taxes".into(), Some(11)),
            ],
            areas: vec![(10, "Home".into()), (11, "Work".into())],
        }
    }

    fn parse(line: &str) -> (String, Target) {
        let parsed = resolve(line, &places());
        (parsed.title, parsed.target)
    }

    #[test]
    fn markers_resolve_in_any_order() {
        assert_eq!(parse("Buy paint +Kitchen tomorrow"), ("Buy paint tomorrow".into(), Target::Project(1)));
        assert_eq!(parse("+kitchen Buy paint tomorrow"), ("Buy paint tomorrow".into(), Target::Project(1)), "any case");
        assert_eq!(parse("Call accountant %Work"), ("Call accountant".into(), Target::Area(11)));
        assert_eq!(parse("Pay 20% +Kitchen tomorrow"), ("Pay 20% tomorrow".into(), Target::Project(1)));
        assert_eq!(parse("Plain title"), ("Plain title".into(), Target::None));
    }

    #[test]
    fn multi_word_and_prefix_names() {
        assert_eq!(parse("Sand floors +Home improvement fri"), ("Sand floors fri".into(), Target::Project(3)));
        assert_eq!(parse("Sand floors +home IMPROVEMENT"), ("Sand floors".into(), Target::Project(3)));
        assert_eq!(parse("File return +tax"), ("File return".into(), Target::Project(4)), "a unique prefix");
        assert_eq!(parse("Call Anna %wo"), ("Call Anna".into(), Target::Area(11)));
    }

    #[test]
    fn ambiguous_or_unknown_markers_stay_text() {
        let parsed = resolve("Buy cake +ki", &places());
        assert_eq!((parsed.title.as_str(), parsed.target), ("Buy cake +ki", Target::None));
        assert_eq!(parsed.notes, ["\"+ki\" matches Kids party, Kitchen"]);
        let parsed = resolve("+1 for this idea", &places());
        assert_eq!((parsed.title.as_str(), parsed.target), ("+1 for this idea", Target::None));
        assert_eq!(parsed.notes, ["no project \"1\""]);
        assert_eq!(parse("Score 100% done"), ("Score 100% done".into(), Target::None), "% after a word is not a marker");
        assert_eq!(parse("Learn C++ +"), ("Learn C++ +".into(), Target::None), "a lone + is text");
    }

    #[test]
    fn last_marker_wins_and_project_beats_area() {
        assert_eq!(parse("Plan +Kitchen +Taxes"), ("Plan".into(), Target::Project(4)));
        let parsed = resolve("Plan +Kitchen %Work", &places());
        assert_eq!((parsed.title.as_str(), parsed.target), ("Plan", Target::Project(1)));
        assert_eq!(parsed.notes, ["Kitchen is in Home"]);
        let parsed = resolve("Plan +Kitchen %Home", &places());
        assert!(parsed.notes.is_empty(), "the project's own area agrees: {:?}", parsed.notes);
        let parsed = resolve("Plan +Kids party %Home", &places());
        assert_eq!(parsed.target, Target::Project(2));
        assert_eq!(parsed.notes, ["Kids party has no area"]);
    }

    #[test]
    fn completions_list_matching_names() {
        assert_eq!(completions("+ki", &places()), ["+Kids party", "+Kitchen"]);
        assert_eq!(completions("+", &places()), ["+Home improvement", "+Kids party", "+Kitchen", "+Taxes"]);
        assert_eq!(completions("%h", &places()), ["%Home"]);
        assert!(completions("+zz", &places()).is_empty());
        assert!(completions("word", &places()).is_empty(), "not a marker");
    }
}
