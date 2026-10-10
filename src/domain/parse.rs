//! Parses what people type into the When prompt.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};

use super::day::Day;
use super::when::When;

pub(crate) const WEEKDAYS: [(Weekday, &str, &str); 7] = [
    (Weekday::Mon, "mon", "monday"),
    (Weekday::Tue, "tue", "tuesday"),
    (Weekday::Wed, "wed", "wednesday"),
    (Weekday::Thu, "thu", "thursday"),
    (Weekday::Fri, "fri", "friday"),
    (Weekday::Sat, "sat", "saturday"),
    (Weekday::Sun, "sun", "sunday"),
];

const MONTHS: [(&str, &str); 12] = [
    ("jan", "january"),
    ("feb", "february"),
    ("mar", "march"),
    ("apr", "april"),
    ("may", "may"),
    ("jun", "june"),
    ("jul", "july"),
    ("aug", "august"),
    ("sep", "september"),
    ("oct", "october"),
    ("nov", "november"),
    ("dec", "december"),
];

/// How numeric dates are written (`date_format` in config.toml). Year-first dates are always
/// understood; the setting decides between day-first and month-first ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateOrder {
    #[default]
    YearMonthDay,
    DayMonthYear,
    MonthDayYear,
}

/// A day written in `order`, as the deadline prompt shows it.
pub fn format_date(day: Day, order: DateOrder) -> String {
    let pattern = match order {
        DateOrder::YearMonthDay => "%Y-%m-%d",
        DateOrder::DayMonthYear => "%d-%m-%Y",
        DateOrder::MonthDayYear => "%m-%d-%Y",
    };
    day.format(pattern).to_string()
}

/// `2026-10-20` in any order; `20-10-2026` or `10-20-2026` as `order` says. `-`, `/` and `.`
/// separate; day and month may have one digit, the year has four.
pub(crate) fn numeric_date(text: &str, order: DateOrder) -> Option<Day> {
    let parts: Vec<&str> = text.split(['-', '/', '.']).collect();
    let [a, b, c] = parts[..] else { return None };
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(|ch| ch.is_ascii_digit())) {
        return None;
    }
    let (year, month, day) = match (a.len(), c.len(), order) {
        (4, 1..=2, _) => (a, b, c),
        (1..=2, 4, DateOrder::DayMonthYear) => (c, b, a),
        (1..=2, 4, DateOrder::MonthDayYear) => (c, a, b),
        _ => return None,
    };
    if month.len() > 2 {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

pub fn parse_when(input: &str, today: Day, order: DateOrder) -> Result<When, String> {
    let text = input.trim().to_lowercase();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    parse_normalized(&text, today, order).ok_or_else(|| {
        let day_or_month_first = [DateOrder::DayMonthYear, DateOrder::MonthDayYear]
            .into_iter()
            .any(|o| numeric_date(&text, o).is_some());
        if order == DateOrder::YearMonthDay && day_or_month_first {
            format!("{} needs date_format = \"DD-MM-YYYY\" or \"MM-DD-YYYY\" in config.toml", input.trim())
        } else {
            format!("Unrecognized date: {}", input.trim())
        }
    })
}

fn parse_normalized(text: &str, today: Day, order: DateOrder) -> Option<When> {
    let date = |d: Day| Some(When::Date(d));
    match text {
        "today" | "tod" => return Some(When::Today),
        "evening" | "tonight" | "this evening" => return Some(When::Evening),
        "tomorrow" | "tom" | "tmr" => return date(today + Duration::days(1)),
        "anytime" => return Some(When::Anytime),
        "someday" => return Some(When::Someday),
        "inbox" => return Some(When::Inbox),
        "next week" => return date(next_weekday(today, Weekday::Mon)),
        "next month" => return date(first_of_next_month(today)),
        _ => {}
    }
    if let Some((weekday, _, _)) = WEEKDAYS.iter().find(|(_, short, long)| text == *short || text == *long) {
        return date(next_weekday(today, *weekday));
    }
    if let Some(days) = relative_days(text) {
        return date(today + Duration::days(days));
    }
    if let Some(d) = numeric_date(text, order) {
        return date(d);
    }
    month_day(text, today).map(When::Date)
}

/// Like `parse_when`, plus an optional time of day for a reminder: `tomorrow 9:00`, `fri at 6pm`,
/// `2026-10-20@07:15`, or just `9am` (today).
pub fn parse_when_time(input: &str, today: Day, order: DateOrder) -> Result<(When, Option<NaiveTime>), String> {
    let text = input.trim().to_lowercase();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (date_part, time) = split_time(&text);
    let Some(time) = time else { return parse_when(input, today, order).map(|w| (w, None)) };
    let time = time.ok_or_else(|| format!("Unrecognized time in: {}", input.trim()))?;
    let when = if date_part.is_empty() { When::Today } else { parse_when(date_part, today, order)? };
    match when {
        When::Today | When::Evening | When::Date(_) => Ok((when, Some(time))),
        _ => Err("A reminder needs a day (today, tomorrow, fri, oct 20…)".to_string()),
    }
}

/// A When plus an optional reminder time.
pub type Scheduled = (When, Option<NaiveTime>);

/// Pulls a When phrase off the end of a new to-do's title (Todoist-style): `Pay rent tomorrow`,
/// `Call mom friday 9am`. Only unambiguous phrases count, so `Call Tom` or `Check inbox` stay titles.
pub fn split_title_when(title: &str, today: Day, order: DateOrder) -> (String, Option<Scheduled>) {
    let words: Vec<&str> = title.split_whitespace().collect();
    for n in (1..words.len().min(6)).rev() {
        let phrase = words[words.len() - n..].join(" ");
        if !safe_in_title(&phrase) {
            continue;
        }
        if let Ok((when, time)) = parse_when_time(&phrase, today, order)
            && !matches!(when, When::Inbox | When::Anytime)
        {
            return (words[..words.len() - n].join(" "), Some((when, time)));
        }
    }
    (title.trim().to_string(), None)
}

/// Rejects short forms that are too likely to be ordinary words in a title.
fn safe_in_title(phrase: &str) -> bool {
    const AMBIGUOUS: [&str; 12] = ["tod", "tom", "tmr", "inbox", "anytime", "mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    phrase.split_whitespace().all(|word| {
        let word = word.to_lowercase();
        let compact_relative = word.starts_with('+')
            || word
                .strip_suffix(['d', 'w'])
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        !AMBIGUOUS.contains(&word.as_str()) && !compact_relative
    })
}

/// Splits a trailing time off. `None` = no time-looking suffix; `Some(None)` = a suffix that is not
/// a valid time.
pub(crate) fn split_time(text: &str) -> (&str, Option<Option<NaiveTime>>) {
    if let Some((date, time)) = text.rsplit_once('@') {
        return (date.trim(), Some(parse_time(time.trim())));
    }
    let (rest, last) = match text.rsplit_once(' ') {
        Some((rest, last)) => (rest, last),
        None => ("", text),
    };
    let looks_like_time = last.contains(':') || last.ends_with("am") || last.ends_with("pm");
    if !looks_like_time || !last.starts_with(|c: char| c.is_ascii_digit()) {
        return (text, None);
    }
    let date = rest.strip_suffix(" at").or_else(|| (rest == "at").then_some("")).unwrap_or(rest);
    (date.trim(), Some(parse_time(last)))
}

/// `9`, `9:30`, `18:30`, `9am`, `9:30pm`, `12am`.
pub(crate) fn parse_time(text: &str) -> Option<NaiveTime> {
    let (clock, meridiem) = if let Some(c) = text.strip_suffix("am") {
        (c, Some(false))
    } else if let Some(c) = text.strip_suffix("pm") {
        (c, Some(true))
    } else {
        (text, None)
    };
    let (h, m) = match clock.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (clock.parse::<u32>().ok()?, 0),
    };
    let h = match meridiem {
        Some(_) if h == 0 || h > 12 => return None,
        Some(false) => h % 12,
        Some(true) => h % 12 + 12,
        None => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// The next `weekday` strictly after `today`.
pub(crate) fn next_weekday(today: Day, weekday: Weekday) -> Day {
    let ahead = (weekday.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64 + 7) % 7;
    today + Duration::days(if ahead == 0 { 7 } else { ahead })
}

pub(crate) fn first_of_next_month(today: Day) -> Day {
    let (year, month) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).expect("first of month exists")
}

/// `+3`, `3d`, `+3d`, `in 3 days`, `2w`, `in 2 weeks` as a number of days.
pub(crate) fn relative_days(text: &str) -> Option<i64> {
    let body = text.strip_prefix("in ").unwrap_or(text);
    if let Some(n) = body.strip_prefix('+') {
        return n.parse().ok().or_else(|| relative_days(n));
    }
    let (number, unit) = match body.split_once(' ') {
        Some((n, unit)) => (n, unit),
        None => body.split_at(body.find(|c: char| !c.is_ascii_digit())?),
    };
    let n: i64 = number.parse().ok()?;
    match unit {
        "d" | "day" | "days" => Some(n),
        "w" | "week" | "weeks" => Some(n * 7),
        _ => None,
    }
}

/// `oct 20`, `20 oct`, `october 20`: this year, or next year if that day has passed.
pub(crate) fn month_day(text: &str, today: Day) -> Option<Day> {
    let (a, b) = text.split_once(' ')?;
    let month_of = |word: &str| MONTHS.iter().position(|(short, long)| word == *short || word == *long);
    let (month, day) = match (month_of(a), month_of(b)) {
        (Some(m), None) => (m, b.parse::<u32>().ok()?),
        (None, Some(m)) => (m, a.parse::<u32>().ok()?),
        _ => return None,
    };
    let month = month as u32 + 1;
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day);
    match this_year {
        Some(d) if d >= today => Some(d),
        _ => NaiveDate::from_ymd_opt(today.year() + 1, month, day),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::day::{from_text, Day};
    use crate::domain::when::When;

    fn d(text: &str) -> Day {
        from_text(text).unwrap()
    }

    fn today() -> Day {
        d("2026-10-09") // a Friday
    }

    #[test]
    fn parses_all_documented_forms() {
        let cases: &[(&str, When)] = &[
            ("today", When::Today),
            ("TOD", When::Today),
            ("evening", When::Evening),
            ("tonight", When::Evening),
            ("this evening", When::Evening),
            ("tomorrow", When::Date(d("2026-10-10"))),
            ("tom", When::Date(d("2026-10-10"))),
            ("tmr", When::Date(d("2026-10-10"))),
            ("anytime", When::Anytime),
            ("someday", When::Someday),
            ("inbox", When::Inbox),
            ("fri", When::Date(d("2026-10-16"))),
            ("friday", When::Date(d("2026-10-16"))),
            ("mon", When::Date(d("2026-10-12"))),
            ("Saturday", When::Date(d("2026-10-10"))),
            ("next week", When::Date(d("2026-10-12"))),
            ("next month", When::Date(d("2026-11-01"))),
            ("+3", When::Date(d("2026-10-12"))),
            ("3d", When::Date(d("2026-10-12"))),
            ("+3d", When::Date(d("2026-10-12"))),
            ("+2w", When::Date(d("2026-10-23"))),
            ("in 3 days", When::Date(d("2026-10-12"))),
            ("in 1 day", When::Date(d("2026-10-10"))),
            ("2w", When::Date(d("2026-10-23"))),
            ("in 2 weeks", When::Date(d("2026-10-23"))),
            ("2026-10-20", When::Date(d("2026-10-20"))),
            ("oct 20", When::Date(d("2026-10-20"))),
            ("20 oct", When::Date(d("2026-10-20"))),
            ("October 20", When::Date(d("2026-10-20"))),
            ("oct 9", When::Date(d("2026-10-09"))),
            ("oct 8", When::Date(d("2027-10-08"))),
            ("jan 5", When::Date(d("2027-01-05"))),
            ("  Tomorrow  ", When::Date(d("2026-10-10"))),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_when(input, today(), DateOrder::default()), Ok(*expected), "input {input:?}");
        }
    }

    #[test]
    fn rejects_garbage() {
        for input in ["blurp", "2026-13-01", "", "feb 30", "in x days"] {
            let err = parse_when(input, today(), DateOrder::default()).unwrap_err();
            assert!(err.starts_with("Unrecognized date"), "{input:?} -> {err}");
        }
    }

    #[test]
    fn parses_times() {
        use chrono::NaiveTime;
        let t = |h, m| Some(NaiveTime::from_hms_opt(h, m, 0).unwrap());
        let cases: &[(&str, When, Option<NaiveTime>)] = &[
            ("tomorrow 9:00", When::Date(d("2026-10-10")), t(9, 0)),
            ("fri at 18:30", When::Date(d("2026-10-16")), t(18, 30)),
            ("today 8am", When::Today, t(8, 0)),
            ("tonight 9pm", When::Evening, t(21, 0)),
            ("2026-10-20@07:15", When::Date(d("2026-10-20")), t(7, 15)),
            ("oct 20 at 12pm", When::Date(d("2026-10-20")), t(12, 0)),
            ("12am", When::Today, t(0, 0)),
            ("someday", When::Someday, None),
            ("oct 20", When::Date(d("2026-10-20")), None),
        ];
        for (input, when, time) in cases {
            assert_eq!(parse_when_time(input, today(), DateOrder::default()), Ok((*when, *time)), "{input:?}");
        }
        assert!(parse_when_time("tomorrow 25:00", today(), DateOrder::default()).is_err());
        assert!(parse_when_time("someday 9am", today(), DateOrder::default()).is_err(), "times need a day");
    }

    #[test]
    fn numeric_dates_follow_the_chosen_order() {
        use DateOrder::*;
        let date = |text: &str, order| parse_when(text, today(), order);
        let oct20 = Ok(When::Date(d("2026-10-20")));
        for text in ["20-10-2026", "20/10/2026", "20.10.2026"] {
            assert_eq!(date(text, DayMonthYear), oct20, "{text}");
        }
        assert_eq!(date("5-3-2027", DayMonthYear), Ok(When::Date(d("2027-03-05"))), "one-digit day and month");
        assert_eq!(date("10/20/2026", MonthDayYear), oct20);
        assert!(date("20/10/2026", MonthDayYear).is_err(), "there is no month 20");
        for order in [YearMonthDay, DayMonthYear, MonthDayYear] {
            assert_eq!(date("2026-10-20", order), oct20, "year-first is never ambiguous");
            assert_eq!(date("2026/10/20", order), oct20);
        }
        assert!(date("31-02-2026", DayMonthYear).is_err(), "no February 31st");
        let hint = date("20-10-2026", YearMonthDay).unwrap_err();
        assert!(hint.contains("date_format"), "points at the setting: {hint}");

        let nine = chrono::NaiveTime::from_hms_opt(9, 0, 0);
        assert_eq!(parse_when_time("20/10/2026 9am", today(), DayMonthYear), Ok((When::Date(d("2026-10-20")), nine)));
        assert_eq!(
            parse_when_time("20.10.2026@07:15", today(), DayMonthYear),
            Ok((When::Date(d("2026-10-20")), chrono::NaiveTime::from_hms_opt(7, 15, 0)))
        );
        assert_eq!(
            split_title_when("Pay rent 20-10-2026", today(), DayMonthYear),
            ("Pay rent".to_string(), Some((When::Date(d("2026-10-20")), None)))
        );
        assert_eq!(split_title_when("Pay rent 20-10-2026", today(), YearMonthDay), ("Pay rent 20-10-2026".to_string(), None));
        assert_eq!(split_title_when("Read chapters 3-4", today(), DayMonthYear), ("Read chapters 3-4".to_string(), None));

        assert_eq!(format_date(d("2026-03-05"), YearMonthDay), "2026-03-05");
        assert_eq!(format_date(d("2026-03-05"), DayMonthYear), "05-03-2026");
        assert_eq!(format_date(d("2026-03-05"), MonthDayYear), "03-05-2026");
    }

    #[test]
    fn extracts_trailing_when_phrases() {
        use chrono::NaiveTime;
        let nine = NaiveTime::from_hms_opt(9, 0, 0);
        let cases: &[(&str, &str, Option<Scheduled>)] = &[
            ("Pay rent tomorrow", "Pay rent", Some((When::Date(d("2026-10-10")), None))),
            ("Call mom friday 9am", "Call mom", Some((When::Date(d("2026-10-16")), nine))),
            ("Learn guitar someday", "Learn guitar", Some((When::Someday, None))),
            ("Review PR in 3 days", "Review PR", Some((When::Date(d("2026-10-12")), None))),
            ("Dentist oct 20 at 9:00", "Dentist", Some((When::Date(d("2026-10-20")), nine))),
            ("Read tonight", "Read", Some((When::Evening, None))),
            ("Plan trip next week", "Plan trip", Some((When::Date(d("2026-10-12")), None))),
            ("Call Tom", "Call Tom", None),
            ("Check inbox", "Check inbox", None),
            ("Buy 2 apples", "Buy 2 apples", None),
            ("Enjoy the sun", "Enjoy the sun", None),
            ("tomorrow", "tomorrow", None),
            ("Call José", "Call José", None),
            ("Pagare il caffè", "Pagare il caffè", None),
        ];
        for (input, title, when) in cases {
            assert_eq!(split_title_when(input, today(), DateOrder::default()), (title.to_string(), *when), "{input:?}");
        }
    }
}
