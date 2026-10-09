//! Parses what people type into the When prompt.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use super::day::{from_text, Day};
use super::when::When;

const WEEKDAYS: [(Weekday, &str, &str); 7] = [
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

pub fn parse_when(input: &str, today: Day) -> Result<When, String> {
    let text = input.trim().to_lowercase();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    parse_normalized(&text, today).ok_or_else(|| format!("Unrecognized date: {}", input.trim()))
}

fn parse_normalized(text: &str, today: Day) -> Option<When> {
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
    if let Some(d) = from_text(text) {
        return date(d);
    }
    month_day(text, today).map(When::Date)
}

/// The next `weekday` strictly after `today`.
fn next_weekday(today: Day, weekday: Weekday) -> Day {
    let ahead = (weekday.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64 + 7) % 7;
    today + Duration::days(if ahead == 0 { 7 } else { ahead })
}

fn first_of_next_month(today: Day) -> Day {
    let (year, month) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).expect("first of month exists")
}

/// `+3`, `3d`, `in 3 days`, `2w`, `in 2 weeks` as a number of days.
fn relative_days(text: &str) -> Option<i64> {
    let body = text.strip_prefix("in ").unwrap_or(text);
    if let Some(n) = body.strip_prefix('+') {
        return n.parse().ok();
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
fn month_day(text: &str, today: Day) -> Option<Day> {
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
            assert_eq!(parse_when(input, today()), Ok(*expected), "input {input:?}");
        }
    }

    #[test]
    fn rejects_garbage() {
        for input in ["blurp", "2026-13-01", "", "feb 30", "in x days"] {
            let err = parse_when(input, today()).unwrap_err();
            assert!(err.starts_with("Unrecognized date"), "{input:?} -> {err}");
        }
    }
}
