//! What a typed to-do line means: its title, `+project` / `%area` / `#tag` markers anywhere, and a
//! schedule at the end (date, time, repeat, deadline) in any order. One parse serves the app, its
//! live preview, quick entry and `omatodo add`. Text in quotes is never read as anything.

use std::collections::HashSet;
use std::ops::Range;

use chrono::NaiveTime;

use super::day::Day;
use super::parse::DateOrder;
use super::repeat::Rule;
use super::when::When;
use super::world::World;

/// The projects, areas and tags a marker can name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// (id, title, area) of open projects.
    pub projects: Vec<(i64, String, Option<i64>)>,
    /// (id, title) of areas.
    pub areas: Vec<(i64, String)>,
    /// (id, title) of tags.
    pub tags: Vec<(i64, String)>,
}

impl Places {
    pub fn from_world(world: &World) -> Places {
        use super::task::{Kind, Status};
        Places {
            projects: world
                .tasks
                .iter()
                .filter(|t| t.kind == Kind::Project && t.status == Status::Open && !t.trashed)
                .map(|t| (t.id, t.title.clone(), t.area))
                .collect(),
            areas: world.areas.iter().map(|a| (a.id, a.title.clone())).collect(),
            tags: world.tags.iter().map(|t| (t.id, t.title.clone())).collect(),
        }
    }
}

/// What a recognized part of the line is, for coloring it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpanKind {
    Project,
    Area,
    Tag,
    Schedule,
}

/// When and how a to-do is scheduled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schedule {
    pub when: Option<When>,
    /// A reminder time (on the When day).
    pub time: Option<NaiveTime>,
    pub deadline: Option<Day>,
    pub repeat: Option<Rule>,
}

/// A `+project`, `%area` or `#tag` in the line that names nothing yet; created with the to-do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewName {
    pub kind: SpanKind,
    pub name: String,
    /// The words it was read from, sign included.
    pub range: Range<usize>,
    /// The closest existing name of its kind, and the words it would replace (Tab).
    pub suggestion: Option<(String, Range<usize>)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedTitle {
    pub title: String,
    pub project: Option<i64>,
    /// Set only when there is no project (a project already has its area).
    pub area: Option<i64>,
    pub tags: Vec<i64>,
    pub schedule: Schedule,
    /// Why a marker stayed text, or which marker gave way.
    pub notes: Vec<String>,
    /// Byte ranges of the line that were recognized, for coloring.
    pub spans: Vec<(Range<usize>, SpanKind)>,
    /// Names the line gives that don't exist yet (their words are not in the title).
    pub new_names: Vec<NewName>,
}

/// What a new to-do line can say, shown before anything is recognized.
pub const LEGEND: &str = "+project  %area  #tag  ·  fri 9am  ·  every monday  ·  \"quotes\" keep text";

/// The line under a to-do being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Help {
    /// Nothing recognized yet: the legend.
    Legend,
    /// Names matching the marker at the cursor, or repeat forms after `every`.
    Hint(String),
    /// What the line means, in plain words.
    Meaning(String),
    /// Enter was pressed on a line that creates something: "Create project "Garden"?  Enter yes · Esc edit".
    Question(String),
}

impl Help {
    /// The hint at the cursor wins; then the meaning; until something is recognized, the legend.
    pub fn pick(before_cursor: &str, places: &Places, meaning: Option<String>) -> Help {
        match (hint(before_cursor, places), meaning) {
            (Some(hint), _) => Help::Hint(hint),
            (None, Some(meaning)) => Help::Meaning(meaning),
            (None, None) => Help::Legend,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Help::Legend => LEGEND,
            Help::Hint(text) | Help::Meaning(text) | Help::Question(text) => text,
        }
    }
}

/// The longest schedule read at the end of a title, in words (`by oct 20 every monday and friday
/// at 9:30 am on friday` is 12).
const MAX_SCHEDULE_WORDS: usize = 12;

/// Reads a typed line: markers anywhere (outside quotes), then the longest run of words at the
/// end that is entirely schedule, leaving at least one word of title.
pub fn parse(line: &str, places: &Places, today: Day, order: DateOrder) -> ParsedTitle {
    parse_with(line, places, Some((today, order)), true)
}

/// Like `parse`, but a marker naming nothing stays text (with a note), as before new names.
pub fn parse_keeping_text(line: &str, places: &Places, today: Day, order: DateOrder) -> ParsedTitle {
    parse_with(line, places, Some((today, order)), false)
}

/// Markers only, no schedule: for `omatodo add --when`, where the schedule is given apart.
pub fn parse_markers(line: &str, places: &Places) -> ParsedTitle {
    parse_with(line, places, None, true)
}

/// Punctuation that ends a name and is never part of one.
const NAME_END: [char; 6] = [',', ';', ':', '.', '!', '?'];

/// The most words a name (existing or new) is read from.
const MAX_NAME_WORDS: usize = 4;

/// `parse` (with `dates`) or `parse_markers` (without), reading markers that name nothing as new
/// names (`allow_new`) or as text.
pub fn parse_with(line: &str, places: &Places, dates: Option<(Day, DateOrder)>, allow_new: bool) -> ParsedTitle {
    let words = split_words(line);
    let mut out = ParsedTitle::default();
    // The last project and area that name something win; markers of each kind are counted.
    let (mut project, mut area): (Option<i64>, Option<i64>) = (None, None);
    let (mut projects, mut areas) = (0, 0);
    let mut unknown: Vec<(usize, Marker, String)> = Vec::new();
    let mut kept: Vec<usize> = Vec::new();
    type LoweredNames<'a> = Vec<(i64, &'a str, String)>;
    let mut name_cache: [Option<LoweredNames<'_>>; 3] = [None, None, None];
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        if let Some((kind, first)) = Marker::of(word.text).filter(|(_, first)| !word.literal && !first.is_empty()) {
            let table = name_cache[kind.slot()].get_or_insert_with(|| names_lower(kind, places));
            match resolve_marker(&words, i, kind, first, table) {
                Resolved::Found(id, span) => {
                    match kind {
                        Marker::Project => (project, projects) = (Some(id), projects + 1),
                        Marker::Area => (area, areas) = (Some(id), areas + 1),
                        Marker::Tag if !out.tags.contains(&id) => out.tags.push(id),
                        Marker::Tag => {}
                    }
                    out.spans.push((word.range.start..words[i + span - 1].range.end, kind.span()));
                    i += span;
                    continue;
                }
                Resolved::Unknown(note) if allow_new && could_be_new(first) => {
                    match kind {
                        Marker::Project => projects += 1,
                        Marker::Area => areas += 1,
                        Marker::Tag => {}
                    }
                    unknown.push((i, kind, note));
                }
                Resolved::Unknown(note) | Resolved::Ambiguous(note) => out.notes.push(note),
            }
        }
        kept.push(i);
        i += 1;
    }
    let existing_project = project;
    // A new name counts when the line is clear: tags always; a project or an area only when it is
    // the line's only one of its kind, and an area only without an existing project (whose own
    // area wins). The others stay text, as before.
    let mut new: Vec<(usize, Marker)> = Vec::new();
    for (at, kind, note) in unknown {
        let counts = match kind {
            Marker::Tag => true,
            Marker::Project => projects == 1,
            Marker::Area => areas == 1 && existing_project.is_none(),
        };
        if counts {
            new.push((at, kind));
        } else {
            out.notes.push(note);
        }
    }

    // The schedule is read from the words that are neither markers nor new names: first to bound
    // the names, then again without the names' words, as the line reads once they exist.
    let mut is_new = vec![false; words.len()];
    for &(at, _) in &new {
        is_new[at] = true;
    }
    let plain: Vec<usize> = kept.iter().copied().filter(|&k| !is_new[k]).collect();
    let read = |without: &[usize]| -> (Vec<usize>, Vec<usize>, Schedule) {
        let filtered: Vec<usize> = if without.is_empty() {
            plain.clone()
        } else {
            let mut skip = vec![false; words.len()];
            for &k in without {
                skip[k] = true;
            }
            plain.iter().copied().filter(|&k| !skip[k]).collect()
        };
        let after_quotes = filtered.iter().rposition(|&k| words[k].literal).map_or(0, |p| p + 1);
        let lowest = after_quotes.max(1).max(filtered.len().saturating_sub(MAX_SCHEDULE_WORDS));
        if let Some((today, order)) = dates
            && lowest < filtered.len()
        {
            let normalized: Vec<String> = filtered[lowest..].iter().map(|&k| normalize(words[k].text)).collect();
            for offset in 0..normalized.len() {
                if let Some(schedule) = read_schedule(&normalized[offset..], today, order, true) {
                    let start = lowest + offset;
                    return (filtered[..start].to_vec(), filtered[start..].to_vec(), schedule);
                }
            }
        }
        (filtered, Vec::new(), Schedule::default())
    };
    let (mut title, mut scheduled, mut schedule) = read(&[]);

    if !new.is_empty() {
        // A new name runs over the title words that follow it, up to the next marker, quoted
        // word, schedule or a word ending in punctuation; tags are one word.
        let mut in_bound = vec![false; words.len()];
        for &k in &title {
            in_bound[k] = true;
        }
        let run = |at: usize, kind: Marker| {
            let mut run = vec![at];
            while kind != Marker::Tag && run.len() < MAX_NAME_WORDS {
                let last = run[run.len() - 1];
                let next = last + 1;
                let ends = words[last].text.ends_with(NAME_END);
                if ends || next >= words.len() || !in_bound[next] || words[next].literal || looks_like_marker(words[next].text) {
                    break;
                }
                run.push(next);
            }
            run
        };
        let full: Vec<(Vec<usize>, Marker)> = new.iter().map(|&(at, kind)| (run(at, kind), kind)).collect();
        let one_word: Vec<(Vec<usize>, Marker)> = new.iter().map(|&(at, kind)| (vec![at], kind)).collect();
        // The title keeps at least one word and the schedule keeps its words: otherwise names
        // shrink to their first word, or stay text.
        let settled = [full, one_word].into_iter().find_map(|runs| {
            let used: Vec<usize> = runs.iter().flat_map(|(r, _)| r[1..].iter().copied()).collect();
            let (title, after, schedule) = read(&used);
            let mut in_after = vec![false; words.len()];
            for &k in &after {
                in_after[k] = true;
            }
            let keeps_schedule = scheduled.iter().all(|&k| in_after[k]);
            (!title.is_empty() && keeps_schedule).then_some((runs, title, after, schedule))
        });
        let Some((runs, settled_title, settled_scheduled, settled_schedule)) = settled else {
            return parse_with(line, places, dates, false);
        };
        (title, scheduled, schedule) = (settled_title, settled_scheduled, settled_schedule);
        let mut seen_new: HashSet<(SpanKind, String)> = HashSet::new();
        for (run, kind) in runs {
            let text_of = |n: usize| {
                let joined: String = run[..n].iter().map(|&k| words[k].text).collect::<Vec<_>>().join(" ");
                joined.strip_prefix(['+', '%', '#']).unwrap_or(&joined).trim_end_matches(NAME_END).to_string()
            };
            let range_of = |n: usize| words[run[0]].range.start..words[run[n - 1]].range.end;
            let table = name_cache[kind.slot()].get_or_insert_with(|| names_lower(kind, places));
            let suggestion = (1..=run.len())
                .filter_map(|n| closest_in_lower(&text_of(n), table).map(|(name, distance)| (distance, n, name)))
                .min_by_key(|&(distance, n, _)| (distance, std::cmp::Reverse(n)))
                .map(|(_, n, name)| (name, range_of(n)));
            out.spans.push((range_of(run.len()), kind.span()));
            let name = text_of(run.len());
            // The same new name twice (`#urgent … #urgent`) is one name.
            if seen_new.insert((kind.span(), name.to_lowercase())) {
                out.new_names.push(NewName { kind: kind.span(), name, range: range_of(run.len()), suggestion });
            }
        }
    }
    out.schedule = schedule;
    for &k in &scheduled {
        push_schedule_span(&mut out.spans, line, words[k].range.clone());
    }

    let title: Vec<&str> = title.iter().map(|&k| words[k].text).collect();
    out.title = title.join(" ").trim_end_matches([',', ';', ':']).to_string();
    out.project = existing_project;
    let existing_area = area;
    out.area = if existing_project.is_some() { None } else { existing_area };
    if let (Some(p), Some(wanted)) = (existing_project, existing_area)
        && let Some((_, name, own)) = places.projects.iter().find(|(id, _, _)| *id == p)
        && *own != Some(wanted)
    {
        let area_name = |id: i64| places.areas.iter().find(|(a, _)| *a == id).map_or("", |(_, n)| n.as_str());
        out.notes.push(match own {
            Some(own) => format!("{name} is in {}", area_name(*own)),
            None => format!("{name} has no area"),
        });
    }
    out.spans.sort_by_key(|(range, _)| range.start);
    out
}

/// A marker that names nothing can name something new when it starts with a letter (`+1` and `#123`
/// stay text) and holds no other marker sign (`+Kitchen%Home` stays text).
fn could_be_new(first: &str) -> bool {
    first.chars().next().is_some_and(char::is_alphabetic) && !first.contains(['+', '%', '#'])
}

fn looks_like_marker(word: &str) -> bool {
    Marker::of(word).is_some_and(|(_, rest)| !rest.is_empty())
}

/// The existing name closest to `name` (a typo of it), if one is close enough.
pub fn suggestion(name: &str, existing: &[&str]) -> Option<String> {
    closest(name, existing).map(|(name, _)| name)
}

/// Maximum name length considered for typo suggestions (guards against unbounded DP work).
const MAX_TYPO_CHARS: usize = 128;

/// The closest existing name and its distance: case-insensitive edits (a swap counts once), at
/// most 1 for names up to 5 letters and 2 for longer; nothing for names under 3 letters.
fn closest(name: &str, existing: &[&str]) -> Option<(String, usize)> {
    let wanted: Vec<char> = name.to_lowercase().chars().collect();
    let most = match wanted.len() {
        0..=2 => return None,
        3..=5 => 1,
        n if n <= MAX_TYPO_CHARS => 2,
        _ => return None,
    };
    let mut cand_chars = Vec::new();
    let mut best: Option<(&str, usize)> = None;
    for &candidate in existing {
        cand_chars.clear();
        cand_chars.extend(candidate.to_lowercase().chars());
        if cand_chars.len().abs_diff(wanted.len()) > most {
            continue;
        }
        let distance = edit_distance(&wanted, &cand_chars);
        if distance > 0 && distance <= most && best.is_none_or(|(_, d)| distance < d) {
            best = Some((candidate, distance));
        }
    }
    best.map(|(name, distance)| (name.to_string(), distance))
}

fn closest_in_lower(name: &str, existing: &[(i64, &str, String)]) -> Option<(String, usize)> {
    let wanted: Vec<char> = name.to_lowercase().chars().collect();
    let most = match wanted.len() {
        0..=2 => return None,
        3..=5 => 1,
        n if n <= MAX_TYPO_CHARS => 2,
        _ => return None,
    };
    let mut cand_chars = Vec::new();
    let mut best: Option<(&str, usize)> = None;
    for &(_, original, ref lower) in existing {
        cand_chars.clear();
        cand_chars.extend(lower.chars());
        if cand_chars.len().abs_diff(wanted.len()) > most {
            continue;
        }
        let distance = edit_distance(&wanted, &cand_chars);
        if distance > 0 && distance <= most && best.is_none_or(|(_, d)| distance < d) {
            best = Some((original, distance));
        }
    }
    best.map(|(name, distance)| (name.to_string(), distance))
}

/// Edits (insert, delete, replace, swap of neighbors) turning `a` into `b` using O(|b|) space.
fn edit_distance(a: &[char], b: &[char]) -> usize {
    let m = b.len();
    let mut prev2 = vec![0usize; m + 1];
    let mut prev1: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];
    for i in 1..=a.len() {
        curr[0] = i;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev2[j - 2] + 1);
            }
            curr[j] = v;
        }
        std::mem::swap(&mut prev2, &mut prev1);
        std::mem::swap(&mut prev1, &mut curr);
    }
    prev1[m]
}

/// A whole text read as a schedule (the When prompt): `fri 9am`, `9am friday`, `every monday 7am`.
/// Short forms count here on their own, and `anytime` and `inbox` are accepted.
pub fn schedule(text: &str, today: Day, order: DateOrder) -> Result<Schedule, String> {
    let words: Vec<String> = text.split_whitespace().map(normalize).collect();
    match words.join(" ").as_str() {
        "anytime" => return Ok(Schedule { when: Some(When::Anytime), ..Schedule::default() }),
        "inbox" => return Ok(Schedule { when: Some(When::Inbox), ..Schedule::default() }),
        _ => {}
    }
    if words.is_empty() {
        return Err("Type a date".to_string());
    }
    read_schedule(&words, today, order, false).ok_or_else(|| match super::parse::parse_when(text, today, order) {
        Err(message) => message,
        Ok(_) => format!("Unrecognized date: {} · try tomorrow, fri 9am or every monday", text.trim()),
    })
}

/// Marker words completing `word` (`+ki` → `+Kids party`, `+Kitchen`), sorted by name.
pub fn completions(word: &str, places: &Places) -> Vec<String> {
    let Some((kind, prefix)) = Marker::of(word) else { return Vec::new() };
    let prefix = prefix.to_lowercase();
    names(kind, places)
        .into_iter()
        .filter(|(_, name)| name.to_lowercase().starts_with(&prefix))
        .map(|(_, name)| format!("{}{name}", kind.sigil()))
        .collect()
}

/// What can follow the text before the cursor: matching names after `+`, `%` or `#`, or repeat
/// forms right after `every`. `None` when there is nothing particular to suggest.
pub fn hint(before_cursor: &str, places: &Places) -> Option<String> {
    let at_word_end = !before_cursor.ends_with(char::is_whitespace);
    let words: Vec<&str> = before_cursor.split_whitespace().collect();
    let current = if at_word_end { words.last().copied().unwrap_or("") } else { "" };
    if let Some((kind, prefix)) = Marker::of(current) {
        let found = completions(current, places);
        return Some(match found.len() {
            0 => format!("no {} starts with \"{prefix}\"", kind.noun()),
            1..=6 => found.join("  "),
            n => format!("{}  …and {} more", found[..6].join("  "), n - 6),
        });
    }
    let before_current = if at_word_end { words.len().checked_sub(2).map(|i| words[i]) } else { words.last().copied() };
    before_current
        .filter(|w| w.eq_ignore_ascii_case("every"))
        .map(|_| "every … day · week · month · weekday · mon,thu · 2 weeks".to_string())
}

/// Pasted text as to-do titles: one per non-empty line, without list markers (`- `, `* `, `• `,
/// `+ `, `1. `, `1) `, and a `[ ]` / `[x]` checkbox after them).
pub fn pasted_titles(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| {
            // A trailing space lets a bare marker (`-`, `- [ ]`, `1.`) strip down to nothing.
            let padded = format!("{} ", line.trim());
            let mut line = padded.as_str();
            if let Some(rest) = ["- ", "* ", "• ", "+ "].iter().find_map(|m| line.strip_prefix(m)) {
                line = rest.trim_start();
            } else if let Some((number, rest)) = line.split_once([')', '.'])
                && !number.is_empty()
                && number.chars().all(|c| c.is_ascii_digit())
                && rest.starts_with(' ')
            {
                line = rest.trim_start();
            }
            if let Some(rest) = ["[ ] ", "[x] ", "[X] "].iter().find_map(|m| line.strip_prefix(m)) {
                line = rest.trim_start();
            }
            line.trim().to_string()
        })
        .filter(|line| !line.is_empty())
        .collect()
}

// ----- words -----

struct Word<'a> {
    text: &'a str,
    range: Range<usize>,
    /// Inside quotes: never a marker, never schedule.
    literal: bool,
}

fn split_words(line: &str) -> Vec<Word<'_>> {
    let mut quoted: Vec<Range<usize>> = Vec::new();
    let mut open = None;
    for (i, c) in line.char_indices() {
        match (open, c) {
            (None, '"' | '“') => open = Some(i),
            (Some(start), '"' | '”') => {
                quoted.push(start..i + c.len_utf8());
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        quoted.push(start..line.len());
    }
    let mut words = Vec::new();
    let mut start = None;
    let mut qi = 0;
    for (i, c) in line.char_indices().chain(std::iter::once((line.len(), ' '))) {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                let range: Range<usize> = s..i;
                while qi < quoted.len() && quoted[qi].end <= range.start {
                    qi += 1;
                }
                let literal = qi < quoted.len() && quoted[qi].start < range.end;
                words.push(Word { text: &line[range.clone()], range, literal });
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    words
}

/// Lowercase, without trailing punctuation that isn't part of a date or time.
fn normalize(word: &str) -> String {
    word.trim_end_matches(['.', ',', ';', '!', '?']).trim_end_matches(':').to_lowercase()
}

/// Adds a schedule word's range, joining it to the previous schedule span when only spaces part them.
fn push_schedule_span(spans: &mut Vec<(Range<usize>, SpanKind)>, line: &str, range: Range<usize>) {
    if let Some((last, SpanKind::Schedule)) = spans.last_mut()
        && last.end <= range.start
        && line[last.end..range.start].trim().is_empty()
    {
        last.end = range.end;
        return;
    }
    spans.push((range, SpanKind::Schedule));
}

// ----- markers -----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Project,
    Area,
    Tag,
}

impl Marker {
    /// `+rest`, `%rest` or `#rest` (rest may be empty).
    fn of(word: &str) -> Option<(Marker, &str)> {
        if let Some(rest) = word.strip_prefix('+') {
            Some((Marker::Project, rest))
        } else if let Some(rest) = word.strip_prefix('%') {
            Some((Marker::Area, rest))
        } else {
            word.strip_prefix('#').map(|rest| (Marker::Tag, rest))
        }
    }

    fn sigil(self) -> char {
        match self {
            Marker::Project => '+',
            Marker::Area => '%',
            Marker::Tag => '#',
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Marker::Project => "project",
            Marker::Area => "area",
            Marker::Tag => "tag",
        }
    }

    fn slot(self) -> usize {
        match self {
            Marker::Project => 0,
            Marker::Area => 1,
            Marker::Tag => 2,
        }
    }

    fn span(self) -> SpanKind {
        match self {
            Marker::Project => SpanKind::Project,
            Marker::Area => SpanKind::Area,
            Marker::Tag => SpanKind::Tag,
        }
    }
}

/// (id, name) a marker of `kind` can name, sorted by name.
fn names(kind: Marker, places: &Places) -> Vec<(i64, &str)> {
    let mut names: Vec<(i64, &str)> = match kind {
        Marker::Project => places.projects.iter().map(|(id, name, _)| (*id, name.as_str())).collect(),
        Marker::Area => places.areas.iter().map(|(id, name)| (*id, name.as_str())).collect(),
        Marker::Tag => places.tags.iter().map(|(id, name)| (*id, name.as_str())).collect(),
    };
    names.sort_by_cached_key(|(id, name)| (name.to_lowercase(), *id));
    names
}

/// (id, name, lowercased name) sorted by lowercased name, computed once per parse.
fn names_lower(kind: Marker, places: &Places) -> Vec<(i64, &str, String)> {
    let mut list: Vec<(i64, &str, String)> = match kind {
        Marker::Project => places.projects.iter().map(|(id, name, _)| (*id, name.as_str(), name.to_lowercase())).collect(),
        Marker::Area => places.areas.iter().map(|(id, name)| (*id, name.as_str(), name.to_lowercase())).collect(),
        Marker::Tag => places.tags.iter().map(|(id, name)| (*id, name.as_str(), name.to_lowercase())).collect(),
    };
    list.sort_by(|a, b| (a.2.as_str(), a.0).cmp(&(b.2.as_str(), b.0)));
    list
}

/// The name a marker at `words[at]` stands for, and how many words it takes: the longest run
/// naming one exactly, else the longest run that begins exactly one name. Err explains why not.
enum Resolved {
    /// (id, words used)
    Found(i64, usize),
    /// Names nothing (the note says so).
    Unknown(String),
    /// Starts more than one name (the note lists them).
    Ambiguous(String),
}

fn resolve_marker(words: &[Word], at: usize, kind: Marker, first: &str, names: &[(i64, &str, String)]) -> Resolved {
    let longest = 1 + words[at + 1..].iter().take(MAX_NAME_WORDS - 1).take_while(|w| !w.literal).count();
    let phrase = |span: usize| {
        let text = std::iter::once(first).chain(words[at + 1..at + span].iter().map(|w| w.text)).collect::<Vec<_>>().join(" ");
        text.trim_end_matches(NAME_END).to_lowercase()
    };
    let phrases: Vec<String> = (1..=longest).map(phrase).collect();
    for span in (1..=longest).rev() {
        let wanted = &phrases[span - 1];
        if let Some((id, _, _)) = names.iter().find(|(_, _, lower)| lower == wanted) {
            return Resolved::Found(*id, span);
        }
    }
    for span in (1..=longest).rev() {
        let wanted = &phrases[span - 1];
        let mut found: Option<i64> = None;
        let mut multiple = false;
        for (id, _, lower) in names {
            if lower.starts_with(wanted) {
                if found.is_some() {
                    multiple = true;
                    break;
                }
                found = Some(*id);
            }
        }
        if let Some(id) = found
            && !multiple
        {
            return Resolved::Found(id, span);
        }
    }
    let wanted = &phrases[0];
    let hits: Vec<&str> = names.iter().filter(|(_, _, lower)| lower.starts_with(wanted)).map(|(_, n, _)| *n).collect();
    if hits.is_empty() {
        Resolved::Unknown(format!("no {} \"{first}\"", kind.noun()))
    } else {
        Resolved::Ambiguous(format!("\"{}\" matches {}", words[at].text, hits.join(", ")))
    }
}

// ----- schedule -----

enum Item {
    Date(When),
    Time(NaiveTime),
    DateTime(When, NaiveTime),
    Deadline(Day),
    Repeat(Rule),
}

/// Reads every word as schedule: at most one date, time, deadline and repeat, in any order.
/// `strict` (titles): short forms like `fri` count only next to an unambiguous schedule word.
fn read_schedule(words: &[String], today: Day, order: DateOrder, strict: bool) -> Option<Schedule> {
    fn fill<T>(slot: &mut Option<T>, value: T) -> Option<()> {
        if slot.is_some() {
            return None;
        }
        *slot = Some(value);
        Some(())
    }
    let mut s = Schedule::default();
    let mut sure = !strict;
    let mut i = 0;
    while i < words.len() {
        let (item, used, ambiguous) = item_at(&words[i..], today, order)?;
        sure |= !ambiguous;
        match item {
            Item::Date(when) => fill(&mut s.when, when)?,
            Item::Time(time) => fill(&mut s.time, time)?,
            Item::DateTime(when, time) => {
                fill(&mut s.when, when)?;
                fill(&mut s.time, time)?;
            }
            Item::Deadline(day) => fill(&mut s.deadline, day)?,
            Item::Repeat(rule) => fill(&mut s.repeat, rule)?,
        }
        i += used;
    }
    let dayless = matches!(s.when, Some(When::Someday | When::Anytime | When::Inbox));
    if !sure || words.is_empty() || (dayless && (s.time.is_some() || s.repeat.is_some())) {
        return None;
    }
    if s.when.is_none() && (s.repeat.is_some() || s.time.is_some()) {
        s.when = Some(first_day(s.repeat.as_ref(), today));
    }
    Some(s)
}

/// Where a repeat (or a lone time) starts: today, or for weekday repeats the first matching day.
fn first_day(repeat: Option<&Rule>, today: Day) -> When {
    use super::parse::add_days_checked;
    use chrono::Datelike;
    match repeat {
        Some(rule) if !rule.weekdays.is_empty() && !rule.weekdays.contains(&today.weekday()) => {
            let day = (1..=7).filter_map(|n| add_days_checked(today, n)).find(|d| rule.weekdays.contains(&d.weekday()));
            day.map_or(When::Today, When::Date)
        }
        _ => When::Today,
    }
}

/// One schedule item starting at `words[0]`: the item, how many words it took, and whether it
/// was only an ambiguous short form.
fn item_at(words: &[String], today: Day, order: DateOrder) -> Option<(Item, usize, bool)> {
    use super::parse::parse_time;
    let first = words[0].as_str();
    match first {
        // `by friday` and `before friday` set a deadline.
        "by" | "before" => {
            let (when, used, _) = date_at(&words[1..], today, order)?;
            return Some((Item::Deadline(day_of(when, today)?), 1 + used, false));
        }
        "on" => {
            let (when, used, _) = date_at(&words[1..], today, order)?;
            return Some((Item::Date(when), 1 + used, false));
        }
        "at" => {
            let (time, used) = time_at(&words[1..]).or_else(|| Some((parse_time(words.get(1)?)?, 1)))?;
            return Some((Item::Time(time), 1 + used, false));
        }
        "every" | "after" => {
            let rest = &words[1..];
            // Up to "2 months on the 15th".
            for take in (1..=rest.len().min(5)).rev() {
                if let Ok(Some(rule)) = super::repeat::parse_rule(&format!("{first} {}", rest[..take].join(" "))) {
                    return Some((Item::Repeat(rule), 1 + take, false));
                }
            }
            return None;
        }
        "daily" | "weekly" | "monthly" | "yearly" | "annually" | "weekdays" => {
            return Some((Item::Repeat(super::repeat::parse_rule(first).ok()??), 1, false));
        }
        _ => {}
    }
    if let Some((date, time)) = first.split_once('@') {
        let (when, _, _) = date_at(&[date.to_string()], today, order)?;
        return Some((Item::DateTime(when, parse_time(time)?), 1, false));
    }
    if let Some((time, used)) = time_at(words) {
        return Some((Item::Time(time), used, false));
    }
    let (when, used, ambiguous) = date_at(words, today, order)?;
    Some((Item::Date(when), used, ambiguous))
}

/// A time starting at `words[0]` and how many words it took: `9am`, `9:30`, `9 am`, `9:30 p.m.`. A
/// bare hour (`9`) is a time only with `am`/`pm` after it (after `at`, the caller takes it alone).
fn time_at(words: &[String]) -> Option<(NaiveTime, usize)> {
    use super::parse::parse_time;
    let first = words.first()?.as_str();
    if !first.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let meridiem = words.get(1).and_then(|w| match w.as_str() {
        "am" | "a.m" => Some("am"),
        "pm" | "p.m" => Some("pm"),
        _ => None,
    });
    let attached = first.ends_with("am") || first.ends_with("pm") || first.ends_with("a.m") || first.ends_with("p.m");
    match meridiem {
        Some(meridiem) if !attached => Some((parse_time(&format!("{first}{meridiem}"))?, 2)),
        _ if attached || first.contains(':') => Some((parse_time(first)?, 1)),
        _ => None,
    }
}

/// A date starting at `words[0]`: the When, how many words it took, and whether it is an
/// ambiguous short form (`fri`, `tom`, `+3`…).
fn date_at(words: &[String], today: Day, order: DateOrder) -> Option<(When, usize, bool)> {
    use super::parse::{add_days_checked, first_of_next_month, month_day, next_weekday, numeric_date, relative_days, WEEKDAYS};
    use chrono::Weekday;
    let first = words.first()?.as_str();
    let date = |d: Day| When::Date(d);
    let weekday = |w: &str| -> Option<(Weekday, bool)> {
        WEEKDAYS.iter().find_map(|(day, short, long)| {
            if w == *long {
                Some((*day, false))
            } else if w == *short {
                Some((*day, true))
            } else {
                None
            }
        })
    };
    if let Some(second) = words.get(1).map(String::as_str) {
        match (first, second) {
            ("this", "evening") => return Some((When::Today, 2, false)),
            ("next", "week") => return Some((date(next_weekday(today, Weekday::Mon)?), 2, false)),
            ("next", "month") => return Some((date(first_of_next_month(today)?), 2, false)),
            ("next", day) if weekday(day).is_some() => {
                return Some((date(next_weekday(today, weekday(day)?.0)?), 2, false));
            }
            ("in", _) => {
                if let Some(third) = words.get(2)
                    && let Some(n) = relative_days(&format!("in {second} {third}"))
                {
                    return Some((date(add_days_checked(today, n)?), 3, false));
                }
                if let Some(n) = relative_days(&format!("in {second}")) {
                    return Some((date(add_days_checked(today, n)?), 2, false));
                }
            }
            _ => {}
        }
        if let Some(d) = month_day(&format!("{first} {second}"), today) {
            return Some((date(d), 2, false));
        }
    }
    match first {
        "today" => return Some((When::Today, 1, false)),
        "tod" => return Some((When::Today, 1, true)),
        "tonight" | "evening" => return Some((When::Today, 1, false)),
        "tomorrow" => return Some((date(add_days_checked(today, 1)?), 1, false)),
        "tom" | "tmr" => return Some((date(add_days_checked(today, 1)?), 1, true)),
        "someday" => return Some((When::Someday, 1, false)),
        _ => {}
    }
    if let Some((day, short)) = weekday(first) {
        return Some((date(next_weekday(today, day)?), 1, short));
    }
    if let Some(d) = numeric_date(first, order) {
        return Some((date(d), 1, false));
    }
    let compact = first.starts_with('+')
        || first.strip_suffix(['d', 'w']).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if compact && let Some(n) = relative_days(first) {
        return Some((date(add_days_checked(today, n)?), 1, true));
    }
    None
}

/// The calendar day a When names (for deadlines).
fn day_of(when: When, today: Day) -> Option<Day> {
    match when {
        When::Date(d) => Some(d),
        When::Today => Some(today),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::from_text;
    use crate::domain::repeat;

    fn places() -> Places {
        Places {
            projects: vec![
                (1, "Kitchen".into(), Some(10)),
                (2, "Kids party".into(), None),
                (3, "Home improvement".into(), Some(10)),
                (4, "Taxes 2026".into(), Some(11)),
                (5, "Monday".into(), None),
                (6, "Next week prep".into(), None),
            ],
            areas: vec![(10, "Home".into()), (11, "Work".into()), (12, "Errands".into())],
            tags: vec![(20, "errands".into()), (21, "calls".into()), (22, "phone".into()), (23, "work".into())],
        }
    }

    fn today() -> Day {
        from_text("2026-10-10").unwrap() // a Saturday
    }

    /// `title | place | tags | when | time | deadline | repeat`, with `-` for nothing.
    fn show(p: &ParsedTitle) -> String {
        let places = places();
        let place = match (p.project, p.area) {
            (Some(id), _) => format!("+{}", places.projects.iter().find(|x| x.0 == id).unwrap().1),
            (None, Some(id)) => format!("%{}", places.areas.iter().find(|x| x.0 == id).unwrap().1),
            _ => "-".into(),
        };
        let tags: Vec<String> = p.tags.iter().map(|id| format!("#{}", places.tags.iter().find(|t| t.0 == *id).unwrap().1)).collect();
        let s = &p.schedule;
        let when = match s.when {
            None => "-".to_string(),
            Some(When::Date(d)) => d.to_string(),
            Some(other) => format!("{other:?}"),
        };
        let dash = |o: Option<String>| o.unwrap_or_else(|| "-".into());
        format!(
            "{} | {place} | {} | {when} | {} | {} | {}",
            p.title,
            if tags.is_empty() { "-".into() } else { tags.join(" ") },
            dash(s.time.map(|t| t.format("%H:%M").to_string())),
            dash(s.deadline.map(|d| d.to_string())),
            dash(s.repeat.as_ref().map(repeat::to_text)),
        )
    }

    const YMD: DateOrder = DateOrder::YearMonthDay;
    const DMY: DateOrder = DateOrder::DayMonthYear;

    #[test]
    fn titles_parse_as_expected() {
        let cases: &[(&str, DateOrder, &str)] = &[
            // markers anywhere, any case, multi-word, by prefix
            ("Buy paint +Kitchen tomorrow", YMD, "Buy paint | +Kitchen | - | 2026-10-11 | - | - | -"),
            ("Buy paint tomorrow +Kitchen", YMD, "Buy paint | +Kitchen | - | 2026-10-11 | - | - | -"),
            ("+Kitchen Buy paint tomorrow", YMD, "Buy paint | +Kitchen | - | 2026-10-11 | - | - | -"),
            ("Buy paint tomorrow 9am +Kitchen", YMD, "Buy paint | +Kitchen | - | 2026-10-11 | 09:00 | - | -"),
            ("Buy paint +kitchen tomorrow 9am %Work", YMD, "Buy paint | +Kitchen | - | 2026-10-11 | 09:00 | - | -"),
            ("BUY PAINT +KITCHEN TOMORROW", YMD, "BUY PAINT | +Kitchen | - | 2026-10-11 | - | - | -"),
            ("Ask +Kids party about cake tomorrow", YMD, "Ask about cake | +Kids party | - | 2026-10-11 | - | - | -"),
            ("Sand floors +home improvement friday", YMD, "Sand floors | +Home improvement | - | 2026-10-16 | - | - | -"),
            ("Sand floors +home improvement fri", YMD, "Sand floors fri | +Home improvement | - | - | - | - | -"),
            ("File return +taxes in 2 weeks", YMD, "File return | +Taxes 2026 | - | 2026-10-24 | - | - | -"),
            ("Plan +Kitchen +Kids party", YMD, "Plan | +Kids party | - | - | - | - | -"),
            // a day of the month, as people write it
            ("Pay rent every month on the 1st", YMD, "Pay rent | - | - | Today | - | - | every 1 month on day 1"),
            ("Water bill every 2 months on the 15th", YMD, "Water bill | - | - | Today | - | - | every 2 months on day 15"),
            ("Draft +Next week prep", YMD, "Draft | +Next week prep | - | - | - | - | -"),
            ("Draft +Next week", YMD, "Draft | +Next week prep | - | - | - | - | -"),
            ("Note +Monday tomorrow", YMD, "Note | +Monday | - | 2026-10-11 | - | - | -"),
            ("Note monday", YMD, "Note | - | - | 2026-10-12 | - | - | -"),
            ("Email +Kitchen%Home", YMD, "Email +Kitchen%Home | - | - | - | - | - | -"),
            ("Call Anna #phone +Taxes", YMD, "Call Anna | +Taxes 2026 | #phone | - | - | - | -"),
            ("Buy milk #errands tomorrow", YMD, "Buy milk | - | #errands | 2026-10-11 | - | - | -"),
            ("Call #calls Anna #phone", YMD, "Call Anna | - | #calls #phone | - | - | - | -"),
            ("Fix bug #123 tomorrow", YMD, "Fix bug #123 | - | - | 2026-10-11 | - | - | -"),
            ("🎂 Cake +kids tomorrow", YMD, "🎂 Cake | +Kids party | - | 2026-10-11 | - | - | -"),
            // date and time in either order, glue words
            ("Call mom friday 9am", YMD, "Call mom | - | - | 2026-10-16 | 09:00 | - | -"),
            ("Call mom 9am friday", YMD, "Call mom | - | - | 2026-10-16 | 09:00 | - | -"),
            ("Call mom friday at 9am", YMD, "Call mom | - | - | 2026-10-16 | 09:00 | - | -"),
            ("Call mom at 9am friday", YMD, "Call mom | - | - | 2026-10-16 | 09:00 | - | -"),
            ("Call mom at 9 on friday", YMD, "Call mom | - | - | 2026-10-16 | 09:00 | - | -"),
            ("Dentist tomorrow at 9", YMD, "Dentist | - | - | 2026-10-11 | 09:00 | - | -"),
            ("Dentist tomorrow at 17:30", YMD, "Dentist | - | - | 2026-10-11 | 17:30 | - | -"),
            ("Dentist on friday", YMD, "Dentist | - | - | 2026-10-16 | - | - | -"),
            ("Meeting next monday", YMD, "Meeting | - | - | 2026-10-12 | - | - | -"),
            ("Meeting next week", YMD, "Meeting | - | - | 2026-10-12 | - | - | -"),
            ("Meeting this evening", YMD, "Meeting | - | - | Today | - | - | -"),
            ("Meet at 3pm", YMD, "Meet | - | - | Today | 15:00 | - | -"),
            ("Gate 9:30", YMD, "Gate | - | - | Today | 09:30 | - | -"),
            ("Train at 7", YMD, "Train | - | - | Today | 07:00 | - | -"),
            ("Lunch at 12", YMD, "Lunch | - | - | Today | 12:00 | - | -"),
            ("Plan trip in 3 days", YMD, "Plan trip | - | - | 2026-10-13 | - | - | -"),
            ("Learn guitar someday", YMD, "Learn guitar | - | - | Someday | - | - | -"),
            // deadlines
            ("Report due by friday", YMD, "Report due | - | - | - | - | 2026-10-16 | -"),
            ("Report by oct 20 tomorrow", YMD, "Report | - | - | 2026-10-11 | - | 2026-10-20 | -"),
            // numeric dates
            ("Pay rent 20-10-2026", DMY, "Pay rent | - | - | 2026-10-20 | - | - | -"),
            ("Pay rent 20/10/2026 18:00", DMY, "Pay rent | - | - | 2026-10-20 | 18:00 | - | -"),
            ("Pay rent 20/10", DMY, "Pay rent 20/10 | - | - | - | - | - | -"),
            ("Flight 2026-10-20@07:15", YMD, "Flight | - | - | 2026-10-20 | 07:15 | - | -"),
            ("Score 3-4 tomorrow", DMY, "Score 3-4 | - | - | 2026-10-11 | - | - | -"),
            // punctuation
            ("Buy paint tomorrow.", YMD, "Buy paint | - | - | 2026-10-11 | - | - | -"),
            ("Call mom, friday", YMD, "Call mom | - | - | 2026-10-16 | - | - | -"),
            // words that only look like dates
            ("Call Tom", YMD, "Call Tom | - | - | - | - | - | -"),
            ("Call Tom tom", YMD, "Call Tom tom | - | - | - | - | - | -"),
            ("Call mom tom 9am", YMD, "Call mom | - | - | 2026-10-11 | 09:00 | - | -"),
            ("Enjoy the sun", YMD, "Enjoy the sun | - | - | - | - | - | -"),
            ("Read 1984 tomorrow", YMD, "Read 1984 | - | - | 2026-10-11 | - | - | -"),
            ("Buy 2 apples", YMD, "Buy 2 apples | - | - | - | - | - | -"),
            ("Room 101", YMD, "Room 101 | - | - | - | - | - | -"),
            ("Watch Friday the 13th", YMD, "Watch Friday the 13th | - | - | - | - | - | -"),
            ("Plan the week", YMD, "Plan the week | - | - | - | - | - | -"),
            ("Fix C++ build tomorrow", YMD, "Fix C++ build | - | - | 2026-10-11 | - | - | -"),
            ("Call José tomorrow", YMD, "Call José | - | - | 2026-10-11 | - | - | -"),
            ("Call mom friday tomorrow", YMD, "Call mom friday | - | - | 2026-10-11 | - | - | -"),
            ("Meeting 9am 10am", YMD, "Meeting 9am | - | - | Today | 10:00 | - | -"),
            ("tomorrow", YMD, "tomorrow | - | - | - | - | - | -"),
            ("+Kitchen", YMD, " | +Kitchen | - | - | - | - | -"),
            ("+Kitchen tomorrow", YMD, "tomorrow | +Kitchen | - | - | - | - | -"),
            // repeats
            ("Water plants every 3 days", YMD, "Water plants | - | - | Today | - | - | every 3 days"),
            ("Water plants daily", YMD, "Water plants | - | - | Today | - | - | every 1 day"),
            ("Pay rent every month", YMD, "Pay rent | - | - | Today | - | - | every 1 month"),
            ("Standup weekdays 9:30", YMD, "Standup | - | - | 2026-10-12 | 09:30 | - | every mon,tue,wed,thu,fri"),
            ("Standup every weekday at 9:30", YMD, "Standup | - | - | 2026-10-12 | 09:30 | - | every mon,tue,wed,thu,fri"),
            ("Gym every mon,thu 7am", YMD, "Gym | - | - | 2026-10-12 | 07:00 | - | every mon,thu"),
            ("Gym 7am every monday and thursday", YMD, "Gym | - | - | 2026-10-12 | 07:00 | - | every mon,thu"),
            ("Market every saturday", YMD, "Market | - | - | Today | - | - | every sat"),
            ("Review %Work every friday 4pm #work", YMD, "Review | %Work | #work | 2026-10-16 | 16:00 | - | every fri"),
            ("Pay rent 20-10-2026 every month", DMY, "Pay rent | - | - | 2026-10-20 | - | - | every 1 month"),
            ("Change filter after 3 months", YMD, "Change filter | - | - | Today | - | - | after 3 months"),
            // quotes keep text literal
            ("Read \"The Weekly\"", YMD, "Read \"The Weekly\" | - | - | - | - | - | -"),
            ("Water plants \"daily\"", YMD, "Water plants \"daily\" | - | - | - | - | - | -"),
            ("Read “+Kitchen tomorrow” notes", YMD, "Read “+Kitchen tomorrow” notes | - | - | - | - | - | -"),
            ("Read \"Dune\" tomorrow", YMD, "Read \"Dune\" | - | - | 2026-10-11 | - | - | -"),
        ];
        let mut failures = Vec::new();
        for (input, order, expected) in cases {
            let got = show(&parse(input, &places(), today(), *order));
            if got != *expected {
                failures.push(format!("{input:?}\n   expected {expected}\n   got      {got}"));
            }
        }
        assert!(failures.is_empty(), "{} of {} titles differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
    }

    #[test]
    fn am_and_pm_may_follow_a_space() {
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        let date = |text| Some(When::Date(from_text(text).unwrap()));
        let cases: &[(&str, &str, Option<When>, Option<NaiveTime>)] = &[
            ("Dentist tomorrow at 9 am", "Dentist", date("2026-10-11"), t(9, 0)),
            ("Dentist Tomorrow at 9 AM", "Dentist", date("2026-10-11"), t(9, 0)),
            ("Dentist tomorrow 9 am", "Dentist", date("2026-10-11"), t(9, 0)),
            ("Dinner 9 pm tomorrow", "Dinner", date("2026-10-11"), t(21, 0)),
            ("Call mom at 9:30 pm friday", "Call mom", date("2026-10-16"), t(21, 30)),
            ("Call mom friday at 9 p.m.", "Call mom", date("2026-10-16"), t(21, 0)),
            ("Call mom friday at 9p.m.", "Call mom", date("2026-10-16"), t(21, 0)),
            ("Gate 9 am", "Gate", Some(When::Today), t(9, 0)),
            ("Night bus at 12 am", "Night bus", Some(When::Today), t(0, 0)),
            // still titles: a bare number, an hour that can't take am/pm
            ("Buy 2 apples", "Buy 2 apples", None, None),
            ("Read 9 am essays", "Read 9 am essays", None, None),
            ("Train at 13 pm", "Train at 13 pm", None, None),
        ];
        for (line, title, when, time) in cases {
            let p = parse(line, &places(), today(), YMD);
            assert_eq!((p.title.as_str(), p.schedule.when, p.schedule.time), (*title, *when, *time), "{line:?}");
        }
        let prompt = schedule("tomorrow at 9 am", today(), YMD).unwrap();
        assert_eq!((prompt.when, prompt.time), (date("2026-10-11"), t(9, 0)), "the When prompt too");
        assert_eq!(schedule("9 pm", today(), YMD).unwrap().time, t(21, 0));
    }

    #[test]
    fn schedule_parts_in_any_order() {
        // Every way of writing each part, combined in every order, means the same schedule.
        let dates = ["friday", "on friday", "oct 16"];
        let times = ["9am", "at 9am", "at 9", "9:00", "9 am", "at 9 am", "9:00 am", "at 9 AM", "9 a.m."];
        let repeat = "every 2 weeks";
        let deadlines = ["by oct 20"];
        let expected = Schedule {
            when: Some(When::Date(from_text("2026-10-16").unwrap())),
            time: NaiveTime::from_hms_opt(9, 0, 0),
            deadline: from_text("2026-10-20"),
            repeat: repeat::parse_rule("every 2 weeks").unwrap(),
        };
        let mut checked = 0;
        for date in dates {
            for time in times {
                {
                    for deadline in deadlines {
                        let parts = [date, time, repeat, deadline];
                        for order in permutations(4) {
                            let tail: Vec<&str> = order.iter().map(|&i| parts[i]).collect();
                            let line = format!("Plan sprint {}", tail.join(" "));
                            let parsed = parse(&line, &places(), today(), YMD);
                            assert_eq!(parsed.title, "Plan sprint", "{line}");
                            assert_eq!(parsed.schedule, expected, "{line}");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 3 * 9 * 24);
    }

    fn permutations(n: usize) -> Vec<Vec<usize>> {
        if n == 0 {
            return vec![Vec::new()];
        }
        let mut all = Vec::new();
        for rest in permutations(n - 1) {
            for at in 0..=rest.len() {
                let mut p = rest.clone();
                p.insert(at, n - 1);
                all.push(p);
            }
        }
        all
    }

    #[test]
    fn notes_explain_markers_left_as_text() {
        let notes = |line: &str| parse(line, &places(), today(), YMD).notes;
        assert_eq!(notes("Buy cake +ki"), ["\"+ki\" matches Kids party, Kitchen"]);
        assert_eq!(notes("+1 for this"), ["no project \"1\""]);
        assert_eq!(notes("Fix bug #123"), ["no tag \"123\""]);
        assert_eq!(notes("Plan +Kitchen %Work"), ["Kitchen is in Home"]);
        assert_eq!(notes("Plan +Kids party %Home"), ["Kids party has no area"]);
        assert!(notes("Plan +Kitchen %Home").is_empty());
    }

    #[test]
    fn spans_mark_what_was_recognized() {
        let line = "Buy paint +kit #errands tomorrow 9am";
        let spans: Vec<(&str, SpanKind)> =
            parse(line, &places(), today(), YMD).spans.into_iter().map(|(r, k)| (&line[r], k)).collect();
        assert_eq!(spans, [("+kit", SpanKind::Project), ("#errands", SpanKind::Tag), ("tomorrow 9am", SpanKind::Schedule)]);
    }

    #[test]
    fn the_when_prompt_reads_a_whole_schedule() {
        let date = |t| Some(When::Date(from_text(t).unwrap()));
        let nine = NaiveTime::from_hms_opt(9, 0, 0);
        assert_eq!(schedule("9am friday", today(), YMD).unwrap().when, date("2026-10-16"));
        assert_eq!(schedule("fri at 9", today(), YMD).unwrap().time, nine, "a prompt may use short forms alone");
        assert_eq!(schedule("tomorrow", today(), YMD).unwrap().when, date("2026-10-11"));
        let weekly = schedule("every monday 7am", today(), YMD).unwrap();
        assert_eq!((weekly.when, weekly.repeat.map(|r| repeat::to_text(&r))), (date("2026-10-12"), Some("every mon".to_string())));
        assert!(schedule("blurp", today(), YMD).unwrap_err().contains("blurp"));
        assert!(schedule("friday tomorrow", today(), YMD).is_err(), "two dates");
        assert!(schedule("someday 9am", today(), YMD).is_err(), "a time needs a day");
        assert!(schedule("anytime every monday", today(), YMD).is_err(), "a repeat needs a day");
        assert_eq!(parse_markers("Pay +Kitchen friday", &places()).title, "Pay friday");
    }

    #[test]
    fn forms_of_the_old_parsers_still_read() {
        use DateOrder::DayMonthYear;
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        let date = |text| Some(When::Date(from_text(text).unwrap()));
        let prompt: &[(&str, Option<When>, Option<NaiveTime>)] = &[
            ("tomorrow 9:00", date("2026-10-11"), t(9, 0)),
            ("fri at 18:30", date("2026-10-16"), t(18, 30)),
            ("today 8am", Some(When::Today), t(8, 0)),
            ("tonight 9pm", Some(When::Today), t(21, 0)),
            ("2026-10-20@07:15", date("2026-10-20"), t(7, 15)),
            ("oct 20 at 12pm", date("2026-10-20"), t(12, 0)),
            ("12am", Some(When::Today), t(0, 0)),
            ("someday", Some(When::Someday), None),
        ];
        for (text, when, time) in prompt {
            let read = schedule(text, today(), YMD).unwrap();
            assert_eq!((read.when, read.time), (*when, *time), "{text:?}");
        }
        assert!(schedule("tomorrow 25:00", today(), YMD).is_err());
        let read = schedule("20.10.2026@07:15", today(), DayMonthYear).unwrap();
        assert_eq!((read.when, read.time), (date("2026-10-20"), t(7, 15)));

        let titles: &[(&str, &str, Option<When>, Option<NaiveTime>)] = &[
            ("Pay rent tomorrow", "Pay rent", date("2026-10-11"), None),
            ("Call mom friday 9am", "Call mom", date("2026-10-16"), t(9, 0)),
            ("Learn guitar someday", "Learn guitar", Some(When::Someday), None),
            ("Review PR in 3 days", "Review PR", date("2026-10-13"), None),
            ("Dentist oct 20 at 9:00", "Dentist", date("2026-10-20"), t(9, 0)),
            ("Read tonight", "Read", Some(When::Today), None),
            ("Plan trip next week", "Plan trip", date("2026-10-12"), None),
            ("Call Tom", "Call Tom", None, None),
            ("Check inbox", "Check inbox", None, None),
            ("Buy 2 apples", "Buy 2 apples", None, None),
            ("Enjoy the sun", "Enjoy the sun", None, None),
            ("Call José", "Call José", None, None),
            ("Pagare il caffè", "Pagare il caffè", None, None),
            ("Read chapters 3-4", "Read chapters 3-4", None, None),
        ];
        for (line, title, when, time) in titles {
            let read = parse(line, &places(), today(), YMD);
            assert_eq!((read.title.as_str(), read.schedule.when, read.schedule.time), (*title, *when, *time), "{line:?}");
        }
        assert_eq!(parse("Pay rent 20-10-2026", &places(), today(), DayMonthYear).schedule.when, date("2026-10-20"));
        assert_eq!(parse("Pay rent 20-10-2026", &places(), today(), YMD).title, "Pay rent 20-10-2026");
    }

    #[test]
    fn pasted_lines_lose_their_list_markers() {
        let text = "- Buy milk\n* Call mom\n• Read\n+ Fix tap\n- [ ] Pay rent\n[x] Water plants\n1. One\n12) Twelve\n\n   \n+Kitchen stays\n3.5 kg flour\n2026-10-20 dentist\n";
        assert_eq!(
            pasted_titles(text),
            ["Buy milk", "Call mom", "Read", "Fix tap", "Pay rent", "Water plants", "One", "Twelve", "+Kitchen stays", "3.5 kg flour", "2026-10-20 dentist"]
        );
        assert_eq!(pasted_titles("Just one"), ["Just one"]);
        assert!(pasted_titles("\n \r\n").is_empty());
    }

    /// The examples in docs/cheatsheet.md, read as the cheatsheet says.
    #[test]
    fn cheatsheet_examples_hold() {
        let read = |line: &str| parse(line, &places(), today(), YMD);
        let date = |text| Some(When::Date(from_text(text).unwrap()));
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        let rule = |p: &ParsedTitle| p.schedule.repeat.as_ref().map(repeat::to_text);

        let standup = read("Standup weekdays 9:30");
        assert_eq!((standup.title.as_str(), standup.schedule.when, standup.schedule.time), ("Standup", date("2026-10-12"), t(9, 30)));
        assert_eq!(rule(&standup).as_deref(), Some("every mon,tue,wed,thu,fri"));
        let gym = read("Gym every mon,thu 7am");
        assert_eq!((gym.title.as_str(), gym.schedule.when, gym.schedule.time), ("Gym", date("2026-10-12"), t(7, 0)));
        let water = read("Water plants every 3 days");
        assert_eq!((water.title.as_str(), water.schedule.when, rule(&water).as_deref()), ("Water plants", Some(When::Today), Some("every 3 days")));
        let call = read("Call mom 9am friday");
        assert_eq!((call.title.as_str(), call.schedule.when, call.schedule.time), ("Call mom", date("2026-10-16"), t(9, 0)));
        let taxes = read("File taxes by oct 20");
        assert_eq!((taxes.title.as_str(), taxes.schedule.when, taxes.schedule.deadline), ("File taxes", None, from_text("2026-10-20")));
        let paint = read("Buy paint +Kitchen #errands tomorrow");
        assert_eq!((paint.title.as_str(), paint.project, paint.tags.as_slice(), paint.schedule.when), ("Buy paint", Some(1), &[20][..], date("2026-10-11")));
        assert_eq!(read("Read \"Tomorrow and tomorrow\"").title, "Read \"Tomorrow and tomorrow\"");
        assert_eq!(read("Score +1 for this").title, "Score +1 for this");
        assert_eq!(read("Call Tom").schedule, Schedule::default());
        let tom = read("Call Tom fri 9am");
        assert_eq!((tom.title.as_str(), tom.schedule.when), ("Call Tom", date("2026-10-16")));
        assert_eq!(read("tomorrow").title, "tomorrow");
    }

    fn when_text(when: Option<When>) -> String {
        match when {
            Some(When::Date(d)) => d.to_string(),
            Some(When::Today) => "Today".to_string(),
            Some(other) => format!("{other:?}"),
            None => "-".to_string(),
        }
    }

    fn sigil_of(kind: SpanKind) -> char {
        match kind {
            SpanKind::Project => '+',
            SpanKind::Area => '%',
            _ => '#',
        }
    }

    /// "title | new names | existing places | when"
    fn read_new(line: &str, places: &Places) -> String {
        let p = parse(line, places, today(), YMD);
        let new: Vec<String> = p.new_names.iter().map(|n| format!("{}{}", sigil_of(n.kind), n.name)).collect();
        let mut existing: Vec<String> = Vec::new();
        existing.extend(p.project.and_then(|id| places.projects.iter().find(|(p, _, _)| *p == id)).map(|(_, n, _)| format!("+{n}")));
        existing.extend(p.area.and_then(|id| places.areas.iter().find(|(a, _)| *a == id)).map(|(_, n)| format!("%{n}")));
        existing.extend(p.tags.iter().filter_map(|id| places.tags.iter().find(|(t, _)| t == id)).map(|(_, n)| format!("#{n}")));
        let or_dash = |v: Vec<String>| if v.is_empty() { "-".to_string() } else { v.join(" ") };
        format!("{} | {} | {} | {}", p.title, or_dash(new), or_dash(existing), when_text(p.schedule.when))
    }

    #[test]
    fn new_names_read_as_agreed() {
        let cases: &[(&str, &str)] = &[
            // the name runs to the next thing omatodo recognizes
            ("Fix fence +Garden work tomorrow at 9am", "Fix fence | +Garden work | - | 2026-10-11"),
            ("Fix fence +Garden tomorrow", "Fix fence | +Garden | - | 2026-10-11"),
            ("Fix fence +Garden", "Fix fence | +Garden | - | -"),
            ("Fix fence +Garden work", "Fix fence | +Garden work | - | -"),
            ("Buy +Garden seeds tomorrow", "Buy | +Garden seeds | - | 2026-10-11"),
            ("Water +Plants every 3 days", "Water | +Plants | - | Today"),
            ("Do it +One two three four five", "Do it five | +One two three four | - | -"),
            ("Fix fence +garden work tomorrow", "Fix fence | +garden work | - | 2026-10-11"),
            ("Café +Ésprit friday", "Café | +Ésprit | - | 2026-10-16"),
            ("Call +Friday", "Call | +Friday | - | -"),
            // the title keeps a word
            ("+Garden fix fence tomorrow", "fix fence | +Garden | - | 2026-10-11"),
            ("+Garden fix fence", "fix fence | +Garden | - | -"),
            ("+Garden", "+Garden | - | - | -"),
            // punctuation and quotes end a name
            ("Fix fence +Garden work, tomorrow", "Fix fence | +Garden work | - | 2026-10-11"),
            ("Call +Mom, then shop", "Call then shop | +Mom | - | -"),
            ("Fix fence +Garden \"work\" tomorrow", "Fix fence \"work\" | +Garden | - | 2026-10-11"),
            ("Read \"+Garden\" tonight", "Read \"+Garden\" | - | - | Today"),
            // markers end a name; areas; several new names
            ("Fix fence +Garden work %Home tomorrow", "Fix fence | +Garden work | %Home | 2026-10-11"),
            ("Fix fence %Home +Garden work", "Fix fence | +Garden work | %Home | -"),
            ("Paint +Garden shed %Outdoor friday", "Paint | +Garden shed %Outdoor | - | 2026-10-16"),
            ("Plan trip %Travel", "Plan trip | %Travel | - | -"),
            ("Plan trip %Travel plans friday", "Plan trip | %Travel plans | - | 2026-10-16"),
            ("Fix fence +Garden work tomorrow at 9am #outdoor", "Fix fence | +Garden work #outdoor | - | 2026-10-11"),
            // tags are one word
            ("Buy milk #groceries for mom", "Buy milk for mom | #groceries | - | -"),
            ("Buy milk #groceries tomorrow", "Buy milk | #groceries | - | 2026-10-11"),
            ("#urgent Call Anna", "Call Anna | #urgent | - | -"),
            ("Call Anna #phone #urgent", "Call Anna | #urgent | #phone | -"),
            // two projects (or areas) with a new one: nothing new, read as before
            ("Plan +Garden +Kitchen", "Plan +Garden | - | +Kitchen | -"),
            ("Plan +Kitchen +Garden", "Plan +Garden | - | +Kitchen | -"),
            ("Plan +Garden +Orchard", "Plan +Garden +Orchard | - | - | -"),
            ("Plan %Outdoor it %Outdoor", "Plan %Outdoor it %Outdoor | - | - | -"),
            ("Plan +Kitchen %Outdoor", "Plan %Outdoor | - | +Kitchen | -"),
            ("Plan #urgent it #urgent", "Plan it | #urgent | - | -"),
            // typos are still new names (the suggestion is separate)
            ("Buy +Kitchn paint tomorrow", "Buy | +Kitchn paint | - | 2026-10-11"),
            // "before" sets a deadline, like "by"
            ("Write report before Friday", "Write report | - | - | -"),
            ("Wash hands before eating", "Wash hands before eating | - | - | -"),
            // not new names: digits, other signs, ambiguous prefixes, existing names
            ("Call +1 for this", "Call +1 for this | - | - | -"),
            ("Fix bug #123 tomorrow", "Fix bug #123 | - | - | 2026-10-11"),
            ("Email +Kitchen%Home", "Email +Kitchen%Home | - | - | -"),
            ("Buy cake +ki", "Buy cake +ki | - | - | -"),
            ("+Kitchen buy paint", "buy paint | - | +Kitchen | -"),
            ("Ask +Kids party about cake tomorrow", "Ask about cake | - | +Kids party | 2026-10-11"),
            ("Note +Monday tomorrow", "Note | - | +Monday | 2026-10-11"),
            ("Prep +Next week", "Prep | - | +Next week prep | -"),
            ("Buy paint +Kitchen, tomorrow", "Buy paint | - | +Kitchen | 2026-10-11"),
        ];
        let mut failures = Vec::new();
        for (line, expected) in cases {
            let got = read_new(line, &places());
            if got != *expected {
                failures.push(format!("{line:?}\n   expected {expected}\n        got {got}"));
            }
        }
        assert!(failures.is_empty(), "{} of {} lines:\n{}", failures.len(), cases.len(), failures.join("\n"));
    }

    /// Lines built from markers in every position, with and without a schedule and quotes.
    fn generated_lines() -> Vec<String> {
        let markers = ["", "+Kitchen", "+kids party", "%Home", "#errands", "+Garden", "+Garden work", "%Outdoor", "#urgent", "+Kitchn", "+1", "#123"];
        let schedules = ["", "tomorrow", "friday 9am", "every monday", "by oct 20", "tomorrow at 9am"];
        let titles = [["Fix", "fence"], ["Buy", "seeds,"], ["\"Read\"", "it"]];
        let mut lines = Vec::new();
        for title in titles {
            for first in markers {
                for second in markers {
                    for schedule in schedules {
                        for layout in 0..4 {
                            let parts: Vec<&str> = match layout {
                                0 => vec![first, title[0], title[1], second, schedule],
                                1 => vec![title[0], first, title[1], schedule, second],
                                2 => vec![title[0], title[1], first, second, schedule],
                                _ => vec![first, second, title[0], title[1], schedule],
                            };
                            lines.push(parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" "));
                        }
                    }
                }
            }
        }
        lines.sort();
        lines.dedup();
        lines
    }

    #[test]
    fn every_word_is_used_once() {
        let lines = generated_lines();
        assert!(lines.len() > 1000, "{} lines", lines.len());
        for line in &lines {
            let p = parse(line, &places(), today(), YMD);
            let words = split_words(line);
            let mut uncovered = Vec::new();
            for word in &words {
                let covering = p.spans.iter().filter(|(r, _)| r.start <= word.range.start && word.range.end <= r.end).count();
                let partial = p.spans.iter().any(|(r, _)| r.start < word.range.end && word.range.start < r.end && !(r.start <= word.range.start && word.range.end <= r.end));
                assert!(covering <= 1 && !partial, "{line:?}: {:?} covered {covering} times", word.text);
                if covering == 0 {
                    uncovered.push(word.text);
                }
            }
            let title = uncovered.join(" ");
            assert_eq!(p.title, title.trim_end_matches([',', ';', ':']), "{line:?}");
        }
    }

    #[test]
    fn created_names_resolve_on_reread() {
        let mut checked = 0;
        for line in generated_lines() {
            let first = parse(&line, &places(), today(), YMD);
            if first.new_names.is_empty() {
                continue;
            }
            // Create them as the app does: areas, then projects in the line's area, then tags.
            let mut places = places();
            let mut next = 100;
            let mut new_area = None;
            for n in first.new_names.iter().filter(|n| n.kind == SpanKind::Area) {
                places.areas.push((next, n.name.clone()));
                new_area = Some(next);
                next += 1;
            }
            let mut new_project = None;
            for n in first.new_names.iter().filter(|n| n.kind == SpanKind::Project) {
                places.projects.push((next, n.name.clone(), new_area.or(first.area)));
                new_project = Some(next);
                next += 1;
            }
            let mut new_tags = Vec::new();
            for n in first.new_names.iter().filter(|n| n.kind == SpanKind::Tag) {
                places.tags.push((next, n.name.clone()));
                new_tags.push(next);
                next += 1;
            }
            let again = parse(&line, &places, today(), YMD);
            assert!(again.new_names.is_empty(), "{line:?}: still new {:?}", again.new_names);
            assert_eq!((&again.title, &again.schedule), (&first.title, &first.schedule), "{line:?}");
            if let Some(project) = new_project {
                assert_eq!(again.project, Some(project), "{line:?}");
            } else if let Some(area) = new_area {
                assert_eq!(again.area, Some(area), "{line:?}");
            }
            assert!(new_tags.iter().all(|t| again.tags.contains(t)), "{line:?}");
            checked += 1;
        }
        assert!(checked > 300, "{checked} lines with new names");
    }

    #[test]
    fn keeping_text_reads_new_names_as_text() {
        for line in generated_lines() {
            let new = parse(&line, &places(), today(), YMD);
            let kept = parse_keeping_text(&line, &places(), today(), YMD);
            assert!(kept.new_names.is_empty(), "{line:?}");
            if new.new_names.is_empty() {
                assert_eq!(new, kept, "{line:?}: without new names both readings agree");
            }
        }
        let kept = parse_keeping_text("Fix fence +Garden work tomorrow", &places(), today(), YMD);
        assert_eq!((kept.title.as_str(), kept.notes.as_slice()), ("Fix fence +Garden work", &["no project \"Garden\"".to_string()][..]));
    }

    #[test]
    fn before_a_date_is_a_deadline() {
        let p = parse("Write report before Friday", &places(), today(), YMD);
        assert_eq!((p.title.as_str(), p.schedule.when, p.schedule.deadline), ("Write report", None, from_text("2026-10-16")));
        assert_eq!(schedule("before oct 20", today(), YMD).unwrap().deadline, from_text("2026-10-20"));
    }

    #[test]
    fn typo_suggestions() {
        let existing = ["Kitchen", "Kids party", "Home", "Work", "errands"];
        let cases: &[(&str, Option<&str>)] = &[
            ("Kitchn", Some("Kitchen")),
            ("Ktichen", Some("Kitchen")),
            ("Kitchenn", Some("Kitchen")),
            ("kITCHN", Some("Kitchen")),
            ("Kids prty", Some("Kids party")),
            ("Hom", Some("Home")),
            ("Wrk", Some("Work")),
            ("errnads", Some("errands")),
            ("Kichn", None),
            ("Garden", None),
            ("Hm", None),
            ("Wo", None),
        ];
        for (name, expected) in cases {
            assert_eq!(suggestion(name, &existing).as_deref(), *expected, "{name:?}");
        }
        let p = parse("Buy +Kitchn paint tomorrow", &places(), today(), YMD);
        let (suggested, range) = p.new_names[0].suggestion.clone().expect("a suggestion");
        assert_eq!((suggested.as_str(), &"Buy +Kitchn paint tomorrow"[range]), ("Kitchen", "+Kitchn"));
        assert_eq!(parse("Buy #errnads", &places(), today(), YMD).new_names[0].suggestion.as_ref().map(|s| s.0.as_str()), Some("errands"));
        assert_eq!(parse("Fix fence +Garden", &places(), today(), YMD).new_names[0].suggestion, None);
    }

    #[test]
    fn completions_and_hints() {
        assert_eq!(completions("+ki", &places()), ["+Kids party", "+Kitchen"]);
        assert_eq!(completions("%h", &places()), ["%Home"]);
        assert_eq!(completions("#e", &places()), ["#errands"]);
        assert!(completions("word", &places()).is_empty());
        assert_eq!(hint("Buy cake +ki", &places()).as_deref(), Some("+Kids party  +Kitchen"));
        assert_eq!(hint("Buy cake +zz", &places()).as_deref(), Some("no project starts with \"zz\""));
        assert!(hint("Gym every ", &places()).unwrap().contains("weekday"));
        assert_eq!(hint("Buy cake", &places()), None);
    }
}
