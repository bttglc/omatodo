//! What a typed to-do line means: its title, `+project` / `%area` / `#tag` markers anywhere, and a
//! schedule at the end (date, time, repeat, deadline) in any order. One parse serves the app, its
//! live preview, quick entry and `omagtd add`. Text in quotes is never read as anything.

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            Help::Hint(text) | Help::Meaning(text) => text,
        }
    }
}

/// The longest schedule read at the end of a title, in words.
const MAX_SCHEDULE_WORDS: usize = 10;

/// Reads a typed line: markers anywhere (outside quotes), then the longest run of words at the
/// end that is entirely schedule, leaving at least one word of title.
pub fn parse(line: &str, places: &Places, today: Day, order: DateOrder) -> ParsedTitle {
    parse_with(line, places, Some((today, order)))
}

/// Markers only, no schedule: for `omagtd add --when`, where the schedule is given apart.
pub fn parse_markers(line: &str, places: &Places) -> ParsedTitle {
    parse_with(line, places, None)
}

fn parse_with(line: &str, places: &Places, dates: Option<(Day, DateOrder)>) -> ParsedTitle {
    let words = split_words(line);
    let mut out = ParsedTitle::default();
    let (mut project, mut area) = (None, None);
    let mut kept: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        if let Some((kind, first)) = Marker::of(word.text).filter(|(_, first)| !word.literal && !first.is_empty()) {
            match resolve_marker(&words, i, kind, first, places) {
                Ok((id, span)) => {
                    match kind {
                        Marker::Project => project = Some(id),
                        Marker::Area => area = Some(id),
                        Marker::Tag if !out.tags.contains(&id) => out.tags.push(id),
                        Marker::Tag => {}
                    }
                    out.spans.push((word.range.start..words[i + span - 1].range.end, kind.span()));
                    i += span;
                    continue;
                }
                Err(note) => out.notes.push(note),
            }
        }
        kept.push(i);
        i += 1;
    }

    let normalized: Vec<String> = kept.iter().map(|&k| normalize(words[k].text)).collect();
    let after_quotes = kept.iter().rposition(|&k| words[k].literal).map_or(0, |p| p + 1);
    let lowest = after_quotes.max(1).max(kept.len().saturating_sub(MAX_SCHEDULE_WORDS));
    let mut title_words = kept.len();
    for start in (lowest..kept.len()).filter(|_| dates.is_some()) {
        let (today, order) = dates.expect("filtered");
        if let Some(schedule) = read_schedule(&normalized[start..], today, order, true) {
            out.schedule = schedule;
            title_words = start;
            for &k in &kept[start..] {
                push_schedule_span(&mut out.spans, line, words[k].range.clone());
            }
            break;
        }
    }

    let title: Vec<&str> = kept[..title_words].iter().map(|&k| words[k].text).collect();
    out.title = title.join(" ").trim_end_matches([',', ';', ':']).to_string();
    out.project = project;
    out.area = if project.is_some() { None } else { area };
    if let (Some(p), Some(wanted)) = (project, area)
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
        Ok(_) => format!("Unrecognized date: {}", text.trim()),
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
    for (i, c) in line.char_indices().chain(std::iter::once((line.len(), ' '))) {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                let range: Range<usize> = s..i;
                let literal = quoted.iter().any(|q| q.start < range.end && range.start < q.end);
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
    names.sort_by_key(|(id, name)| (name.to_lowercase(), *id));
    names
}

/// The name a marker at `words[at]` stands for, and how many words it takes: the longest run
/// naming one exactly, else the longest run that begins exactly one name. Err explains why not.
fn resolve_marker(words: &[Word], at: usize, kind: Marker, first: &str, places: &Places) -> Result<(i64, usize), String> {
    let names = names(kind, places);
    let longest = 1 + words[at + 1..].iter().take(3).take_while(|w| !w.literal).count();
    let phrase = |span: usize| {
        std::iter::once(first).chain(words[at + 1..at + span].iter().map(|w| w.text)).collect::<Vec<_>>().join(" ").to_lowercase()
    };
    for span in (1..=longest).rev() {
        let wanted = phrase(span);
        if let Some((id, _)) = names.iter().find(|(_, name)| name.to_lowercase() == wanted) {
            return Ok((*id, span));
        }
    }
    for span in (1..=longest).rev() {
        let wanted = phrase(span);
        let hits: Vec<&(i64, &str)> = names.iter().filter(|(_, name)| name.to_lowercase().starts_with(&wanted)).collect();
        if let [(id, _)] = hits[..] {
            return Ok((*id, span));
        }
    }
    let wanted = first.to_lowercase();
    let hits: Vec<&str> = names.iter().filter(|(_, name)| name.to_lowercase().starts_with(&wanted)).map(|(_, n)| *n).collect();
    Err(if hits.is_empty() {
        format!("no {} \"{first}\"", kind.noun())
    } else {
        format!("\"{}\" matches {}", words[at].text, hits.join(", "))
    })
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
    use chrono::Datelike;
    match repeat {
        Some(rule) if !rule.weekdays.is_empty() && !rule.weekdays.contains(&today.weekday()) => {
            let day = (1..=7).map(|n| today + chrono::Duration::days(n)).find(|d| rule.weekdays.contains(&d.weekday()));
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
        "by" => {
            let (when, used, _) = date_at(&words[1..], today, order)?;
            return Some((Item::Deadline(day_of(when, today)?), 1 + used, false));
        }
        "on" => {
            let (when, used, _) = date_at(&words[1..], today, order)?;
            return Some((Item::Date(when), 1 + used, false));
        }
        "at" => return Some((Item::Time(parse_time(words.get(1)?)?), 2, false)),
        "every" | "after" => {
            let rest = &words[1..];
            for take in (1..=rest.len().min(4)).rev() {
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
    let looks_like_time =
        first.starts_with(|c: char| c.is_ascii_digit()) && (first.contains(':') || first.ends_with("am") || first.ends_with("pm"));
    if looks_like_time {
        return Some((Item::Time(parse_time(first)?), 1, false));
    }
    let (when, used, ambiguous) = date_at(words, today, order)?;
    Some((Item::Date(when), used, ambiguous))
}

/// A date starting at `words[0]`: the When, how many words it took, and whether it is an
/// ambiguous short form (`fri`, `tom`, `+3`…).
fn date_at(words: &[String], today: Day, order: DateOrder) -> Option<(When, usize, bool)> {
    use super::parse::{first_of_next_month, month_day, next_weekday, numeric_date, relative_days, WEEKDAYS};
    use chrono::{Duration, Weekday};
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
            ("this", "evening") => return Some((When::Evening, 2, false)),
            ("next", "week") => return Some((date(next_weekday(today, Weekday::Mon)), 2, false)),
            ("next", "month") => return Some((date(first_of_next_month(today)), 2, false)),
            ("next", day) if weekday(day).is_some() => {
                return Some((date(next_weekday(today, weekday(day)?.0)), 2, false));
            }
            ("in", _) => {
                if let Some(third) = words.get(2)
                    && let Some(n) = relative_days(&format!("in {second} {third}"))
                {
                    return Some((date(today + Duration::days(n)), 3, false));
                }
                if let Some(n) = relative_days(&format!("in {second}")) {
                    return Some((date(today + Duration::days(n)), 2, false));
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
        "tonight" | "evening" => return Some((When::Evening, 1, false)),
        "tomorrow" => return Some((date(today + Duration::days(1)), 1, false)),
        "tom" | "tmr" => return Some((date(today + Duration::days(1)), 1, true)),
        "someday" => return Some((When::Someday, 1, false)),
        _ => {}
    }
    if let Some((day, short)) = weekday(first) {
        return Some((date(next_weekday(today, day)), 1, short));
    }
    if let Some(d) = numeric_date(first, order) {
        return Some((date(d), 1, false));
    }
    let compact = first.starts_with('+')
        || first.strip_suffix(['d', 'w']).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if compact && let Some(n) = relative_days(first) {
        return Some((date(today + Duration::days(n)), 1, true));
    }
    None
}

/// The calendar day a When names (for deadlines).
fn day_of(when: When, today: Day) -> Option<Day> {
    match when {
        When::Date(d) => Some(d),
        When::Today | When::Evening => Some(today),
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
            ("Meeting this evening", YMD, "Meeting | - | - | Evening | - | - | -"),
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
    fn schedule_parts_in_any_order() {
        // Every way of writing each part, combined in every order, means the same schedule.
        let dates = ["friday", "on friday", "oct 16"];
        let times = ["9am", "at 9am", "at 9", "9:00"];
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
        assert_eq!(checked, 3 * 4 * 24);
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
            ("tonight 9pm", Some(When::Evening), t(21, 0)),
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
            ("Read tonight", "Read", Some(When::Evening), None),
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
