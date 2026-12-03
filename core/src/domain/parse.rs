//! Dates and times as people type them: the words the title parser builds on, and the Deadline prompt.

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
    if month.len() > 2 || day.len() > 2 {
        return None;
    }
    let year: i32 = year.parse().ok().filter(|y| (1..=9999).contains(y))?;
    NaiveDate::from_ymd_opt(year, month.parse().ok()?, day.parse().ok()?)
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
            format!("Unrecognized date: {} · try tomorrow, fri, oct 20 or in 3 days", input.trim())
        }
    })
}

pub(crate) fn add_days_checked(today: Day, days: i64) -> Option<Day> {
    Duration::try_days(days).and_then(|d| today.checked_add_signed(d))
}

fn parse_normalized(text: &str, today: Day, order: DateOrder) -> Option<When> {
    let date = |d: Day| Some(When::Date(d));
    match text {
        "today" | "tod" => return Some(When::Today),
        "evening" | "tonight" | "this evening" => return Some(When::Today),
        "tomorrow" | "tom" | "tmr" => return add_days_checked(today, 1).map(When::Date),
        "anytime" => return Some(When::Anytime),
        "someday" => return Some(When::Someday),
        "inbox" => return Some(When::Inbox),
        "next week" => return next_weekday(today, Weekday::Mon).map(When::Date),
        "next month" => return first_of_next_month(today).map(When::Date),
        _ => {}
    }
    if let Some((weekday, _, _)) = WEEKDAYS.iter().find(|(_, short, long)| text == *short || text == *long) {
        return next_weekday(today, *weekday).map(When::Date);
    }
    if let Some(days) = relative_days(text) {
        return add_days_checked(today, days).map(When::Date);
    }
    if let Some(d) = numeric_date(text, order) {
        return date(d);
    }
    month_day(text, today).map(When::Date)
}

fn parse_ascii_u32(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `9`, `9:30`, `18:30`, `9am`, `9:30pm`, `12am`, `9p.m` (a final `.` is already gone).
pub(crate) fn parse_time(text: &str) -> Option<NaiveTime> {
    let (clock, meridiem) = if let Some(c) = text.strip_suffix("am").or_else(|| text.strip_suffix("a.m")) {
        (c, Some(false))
    } else if let Some(c) = text.strip_suffix("pm").or_else(|| text.strip_suffix("p.m")) {
        (c, Some(true))
    } else {
        (text, None)
    };
    let (h, m) = match clock.split_once(':') {
        Some((h, m)) if m.len() == 2 => (parse_ascii_u32(h)?, parse_ascii_u32(m)?),
        Some(_) => return None,
        None => (parse_ascii_u32(clock)?, 0),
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
pub(crate) fn next_weekday(today: Day, weekday: Weekday) -> Option<Day> {
    let ahead = (weekday.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64 + 7) % 7;
    add_days_checked(today, if ahead == 0 { 7 } else { ahead })
}

pub(crate) fn first_of_next_month(today: Day) -> Option<Day> {
    let (year, month) = if today.month() == 12 { (today.year().checked_add(1)?, 1) } else { (today.year(), today.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1)
}

/// `+3`, `3d`, `+3d`, `in 3 days`, `2w`, `in 2 weeks` as a number of days.
pub(crate) fn relative_days(text: &str) -> Option<i64> {
    let (has_in, body) = match text.strip_prefix("in ") {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (has_plus, body) = if !has_in {
        match body.strip_prefix('+') {
            Some(rest) => (true, rest),
            None => (false, body),
        }
    } else {
        (false, body)
    };
    if has_plus && !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        return parse_ascii_u32(body).map(i64::from);
    }
    let (number, unit) = match body.split_once(' ') {
        Some((n, unit)) => (n, unit),
        None => body.split_at(body.find(|c: char| !c.is_ascii_digit())?),
    };
    let n = i64::from(parse_ascii_u32(number)?);
    match unit {
        "d" | "day" | "days" => Some(n),
        "w" | "week" | "weeks" => n.checked_mul(7),
        _ => None,
    }
}

/// `oct 20`, `20 oct`, `october 20`: this year, or next year if that day has passed.
pub(crate) fn month_day(text: &str, today: Day) -> Option<Day> {
    let (a, b) = text.split_once(' ')?;
    let month_of = |word: &str| MONTHS.iter().position(|(short, long)| word == *short || word == *long);
    let (month, day) = match (month_of(a), month_of(b)) {
        (Some(m), None) => (m, parse_ascii_u32(b)?),
        (None, Some(m)) => (m, parse_ascii_u32(a)?),
        _ => return None,
    };
    let month = month as u32 + 1;
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day);
    match this_year {
        Some(d) if d >= today => Some(d),
        _ => NaiveDate::from_ymd_opt(today.year().checked_add(1)?, month, day),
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
            ("evening", When::Today),
            ("tonight", When::Today),
            ("this evening", When::Today),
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
            assert!(err.contains("try tomorrow"), "an error says what would work: {err}");
        }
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

        assert_eq!(format_date(d("2026-03-05"), YearMonthDay), "2026-03-05");
        assert_eq!(format_date(d("2026-03-05"), DayMonthYear), "05-03-2026");
        assert_eq!(format_date(d("2026-03-05"), MonthDayYear), "03-05-2026");
    }

    #[test]
    fn pathological_inputs_never_overflow_or_panic() {
        let pluses = "+".repeat(10_000);
        assert!(parse_when(&pluses, today(), DateOrder::default()).is_err());
        assert!(parse_when("+999999999", today(), DateOrder::default()).is_err());
        assert!(parse_when("in 999999999 days", today(), DateOrder::default()).is_err());
        assert!(parse_when("0000-01-01", today(), DateOrder::default()).is_err());
        assert!(parse_when("-0001-01-01", today(), DateOrder::default()).is_err());
        assert!(parse_time("9:5").is_none());
        assert!(parse_when("tomorrow", NaiveDate::MAX, DateOrder::default()).is_err());
    }
}
