//! Repeat rules: "every 2 weeks", "every mon,thu", "after 3 days" and their next dates.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use super::day::Day;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    /// On a fixed schedule, whether or not the last one was done.
    Schedule,
    /// The next one is due `every unit`s after the previous one was completed.
    AfterCompletion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub every: u32,
    pub unit: Unit,
    /// For weekly rules: the weekdays it falls on (empty = the anchor's weekday).
    pub weekdays: Vec<Weekday>,
    pub mode: RepeatMode,
    /// For monthly and yearly schedules: the day of the month (shorter months use their last day).
    pub day: Option<u32>,
}

const WEEKDAYS: [(Weekday, &str, &str); 7] = [
    (Weekday::Mon, "mon", "monday"),
    (Weekday::Tue, "tue", "tuesday"),
    (Weekday::Wed, "wed", "wednesday"),
    (Weekday::Thu, "thu", "thursday"),
    (Weekday::Fri, "fri", "friday"),
    (Weekday::Sat, "sat", "saturday"),
    (Weekday::Sun, "sun", "sunday"),
];

fn unit_of(word: &str) -> Option<Unit> {
    match word.trim_end_matches('s') {
        "day" => Some(Unit::Day),
        "week" => Some(Unit::Week),
        "month" => Some(Unit::Month),
        "year" => Some(Unit::Year),
        _ => None,
    }
}

fn weekday_of(word: &str) -> Option<Weekday> {
    WEEKDAYS.iter().find(|(_, short, long)| word == *short || word == *long).map(|(d, _, _)| *d)
}

/// The longest interval a rule takes ("every 1000 days"): longer ones are typing slips, and a date
/// that far on would leave the calendar.
pub const MAX_EVERY: u32 = 1000;

/// `Ok(None)` means "stop repeating" (`none`, `never`, `stop`, or nothing).
pub fn parse_rule(text: &str) -> Result<Option<Rule>, String> {
    let text = text.trim().to_lowercase();
    let schedule = |every, unit| Ok(Some(Rule { every, unit, weekdays: Vec::new(), mode: RepeatMode::Schedule, day: None }));
    match text.as_str() {
        "" | "none" | "never" | "stop" => return Ok(None),
        "daily" => return schedule(1, Unit::Day),
        "weekly" => return schedule(1, Unit::Week),
        "monthly" => return schedule(1, Unit::Month),
        "yearly" | "annually" => return schedule(1, Unit::Year),
        "weekdays" | "every weekday" => {
            let weekdays = WEEKDAYS[..5].iter().map(|(d, _, _)| *d).collect();
            return Ok(Some(Rule { every: 1, unit: Unit::Week, weekdays, mode: RepeatMode::Schedule, day: None }));
        }
        _ => {}
    }
    let error = || format!("Unrecognized repeat: {text} (try daily, every 2 weeks, every mon,thu, after 3 days)");
    let (mode, rest) = if let Some(rest) = text.strip_prefix("every ") {
        (RepeatMode::Schedule, rest)
    } else if let Some(rest) = text.strip_prefix("after ") {
        (RepeatMode::AfterCompletion, rest)
    } else {
        return Err(error());
    };
    let mut words: Vec<&str> = rest.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty() && *w != "and").collect();
    // Stored monthly/yearly rules carry their day: "every 1 month on day 31".
    let mut day = None;
    if let [.., "on", "day", n] = words.as_slice() {
        day = Some(n.parse::<u32>().ok().filter(|d| (1..=31).contains(d)).ok_or_else(error)?);
        words.truncate(words.len() - 3);
    } else if let [.., "on", "the", n] | [.., "on", n] = words.as_slice()
        && let Some(n) = day_of_month(n)
    {
        // As people write it: "every month on the 1st", "every 2 months on 15".
        day = Some(n.filter(|d| (1..=31).contains(d)).ok_or_else(error)?);
        let used = if words[words.len() - 2] == "the" { 3 } else { 2 };
        words.truncate(words.len() - used);
    }
    // "every mon,thu" / "every monday and friday"
    if mode == RepeatMode::Schedule && day.is_none() && !words.is_empty() && words.iter().all(|w| weekday_of(w).is_some()) {
        let mut weekdays: Vec<Weekday> = words.iter().filter_map(|w| weekday_of(w)).collect();
        weekdays.sort_by_key(|d| d.num_days_from_monday());
        weekdays.dedup();
        return Ok(Some(Rule { every: 1, unit: Unit::Week, weekdays, mode, day: None }));
    }
    let (every, unit) = match words.as_slice() {
        [unit] => (1, unit_of(unit).ok_or_else(error)?),
        [n, unit] => (n.parse::<u32>().map_err(|_| error())?, unit_of(unit).ok_or_else(error)?),
        _ => return Err(error()),
    };
    if every == 0 || every > MAX_EVERY || (day.is_some() && !(mode == RepeatMode::Schedule && matches!(unit, Unit::Month | Unit::Year))) {
        return Err(error());
    }
    Ok(Some(Rule { every, unit, weekdays: Vec::new(), mode, day }))
}

/// "1st", "15th", "31": a day of the month (`Some(None)` when it is a number but no day).
fn day_of_month(word: &str) -> Option<Option<u32>> {
    let digits = ["st", "nd", "rd", "th"].iter().find_map(|s| word.strip_suffix(s)).unwrap_or(word);
    let n: u32 = digits.parse().ok()?;
    Some(Some(n).filter(|d| (1..=31).contains(d)))
}

fn unit_name(unit: Unit, plural: bool) -> &'static str {
    match (unit, plural) {
        (Unit::Day, false) => "day",
        (Unit::Day, true) => "days",
        (Unit::Week, false) => "week",
        (Unit::Week, true) => "weeks",
        (Unit::Month, false) => "month",
        (Unit::Month, true) => "months",
        (Unit::Year, false) => "year",
        (Unit::Year, true) => "years",
    }
}

fn weekday_list(rule: &Rule, long: bool) -> Vec<String> {
    rule.weekdays
        .iter()
        .filter_map(|d| WEEKDAYS.iter().find(|(w, _, _)| w == d))
        .map(|(_, short, _)| {
            let mut name = short.to_string();
            if long {
                name[..1].make_ascii_uppercase();
            }
            name
        })
        .collect()
}

/// The stored form; `parse_rule` reads it back.
pub fn to_text(rule: &Rule) -> String {
    if !rule.weekdays.is_empty() {
        return format!("every {}", weekday_list(rule, false).join(","));
    }
    let lead = if rule.mode == RepeatMode::Schedule { "every" } else { "after" };
    let on = rule.day.map(|d| format!(" on day {d}")).unwrap_or_default();
    format!("{lead} {} {}{on}", rule.every, unit_name(rule.unit, rule.every != 1))
}

/// Pins a monthly or yearly schedule to the day of the month it starts on, so a rule set on the
/// 31st returns to the 31st after a short month.
pub fn anchored(rule: &Rule, anchor: Day) -> Rule {
    let mut rule = rule.clone();
    if rule.mode == RepeatMode::Schedule && matches!(rule.unit, Unit::Month | Unit::Year) && rule.day.is_none() {
        rule.day = Some(anchor.day());
    }
    rule
}

/// Human description: "Every 2 weeks", "Every Mon, Thu", "3 days after completion".
pub fn describe(rule: &Rule) -> String {
    if rule.weekdays.len() == 5 && rule.weekdays.iter().all(|d| d.num_days_from_monday() < 5) {
        return "Weekdays".to_string();
    }
    if !rule.weekdays.is_empty() {
        return format!("Every {}", weekday_list(rule, true).join(", "));
    }
    let amount = if rule.every == 1 {
        unit_name(rule.unit, false).to_string()
    } else {
        format!("{} {}", rule.every, unit_name(rule.unit, true))
    };
    match rule.mode {
        RepeatMode::Schedule => format!("Every {amount}"),
        RepeatMode::AfterCompletion => {
            let amount = if rule.every == 1 { format!("1 {}", unit_name(rule.unit, false)) } else { amount };
            format!("{amount} after completion")
        }
    }
}

/// `months` later, on `day_of_month` (or the month's last day when it is shorter); the calendar's
/// last day when that is beyond it.
fn add_months(day: Day, months: u64, day_of_month: Option<u32>) -> Day {
    let Ok(months) = i64::try_from(months) else { return NaiveDate::MAX };
    let Some(total) = i64::from(day.year())
        .checked_mul(12)
        .and_then(|y| y.checked_add(i64::from(day.month0())))
        .and_then(|ym| ym.checked_add(months))
    else {
        return NaiveDate::MAX;
    };
    let (year, month0) = (total.div_euclid(12), total.rem_euclid(12) as u32);
    let Ok(year) = i32::try_from(year) else { return NaiveDate::MAX };
    let target_day = day_of_month.unwrap_or(day.day()).clamp(1, 31);
    (1..=target_day).rev().find_map(|d| NaiveDate::from_ymd_opt(year, month0 + 1, d)).unwrap_or(NaiveDate::MAX)
}

/// `days` later; the calendar's last day when that is beyond it.
fn add_days(day: Day, days: i64) -> Day {
    Duration::try_days(days).and_then(|d| day.checked_add_signed(d)).unwrap_or(NaiveDate::MAX)
}

/// The first occurrence strictly after `from` (the calendar's last day when none is left).
pub fn next_after(rule: &Rule, from: Day) -> Day {
    let every = rule.every.max(1);
    match rule.unit {
        Unit::Day => add_days(from, i64::from(every)),
        Unit::Week if !rule.weekdays.is_empty() => {
            (1..=7).map(|n| add_days(from, n)).find(|d| rule.weekdays.contains(&d.weekday())).unwrap_or(NaiveDate::MAX)
        }
        Unit::Week => add_days(from, i64::from(every) * 7),
        Unit::Month => add_months(from, u64::from(every), rule.day),
        Unit::Year => add_months(from, 12 * u64::from(every), rule.day),
    }
}

/// The last scheduled occurrence on or before `limit` starting at `start` (returns `start` if `start > limit`).
/// Advances analytically for fixed intervals so ancient start dates never spin.
pub fn latest_on_or_before(rule: &Rule, start: Day, limit: Day) -> Day {
    if start >= limit {
        return start;
    }
    let every = i64::from(rule.every.max(1));
    let mut occurrence = match rule.unit {
        Unit::Day => {
            let diff = limit.signed_duration_since(start).num_days();
            let steps = diff / every;
            add_days(start, steps.saturating_mul(every))
        }
        Unit::Week if rule.weekdays.is_empty() => {
            let step_days = every * 7;
            let diff = limit.signed_duration_since(start).num_days();
            let steps = diff / step_days;
            add_days(start, steps.saturating_mul(step_days))
        }
        Unit::Week => {
            // Jump whole weeks to just before `limit`, then step the final week.
            let diff = limit.signed_duration_since(start).num_days();
            if diff > 14 {
                let weeks = (diff - 7) / 7;
                add_days(start, weeks.saturating_mul(7))
            } else {
                start
            }
        }
        Unit::Month | Unit::Year => {
            let step_months = if rule.unit == Unit::Year { every * 12 } else { every };
            let start_m = i64::from(start.year()) * 12 + i64::from(start.month0());
            let limit_m = i64::from(limit.year()) * 12 + i64::from(limit.month0());
            let diff_m = limit_m - start_m;
            if diff_m > step_months {
                let steps = (diff_m / step_months - 1).max(0) as u64;
                add_months(start, steps.saturating_mul(step_months as u64), rule.day)
            } else {
                start
            }
        }
    };
    let mut next = next_after(rule, occurrence);
    while next <= limit && next > occurrence {
        occurrence = next;
        next = next_after(rule, occurrence);
    }
    occurrence
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_of_the_month_reads_as_people_write_it() {
        let monthly = |every, day| Some(Rule { every, unit: Unit::Month, weekdays: Vec::new(), mode: RepeatMode::Schedule, day: Some(day) });
        assert_eq!(parse_rule("every month on the 1st").unwrap(), monthly(1, 1));
        assert_eq!(parse_rule("every 2 months on the 15th").unwrap(), monthly(2, 15));
        assert_eq!(parse_rule("every month on 31").unwrap(), monthly(1, 31));
        assert_eq!(parse_rule("every year on the 3rd").unwrap().unwrap().day, Some(3));
        assert!(parse_rule("every week on the 1st").is_err(), "a week has no day of the month");
        assert!(parse_rule("every month on the 32nd").is_err());
    }

    #[test]
    fn huge_intervals_are_refused_and_never_overflow() {
        for text in ["every 4000000000 days", "every 1001 weeks", "after 300000000 months", "every 200000000 years"] {
            assert!(parse_rule(text).is_err(), "{text}");
        }
        assert!(parse_rule("every 1000 days").unwrap().is_some());
        let from = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        for unit in [Unit::Day, Unit::Week, Unit::Month, Unit::Year] {
            let rule = Rule { every: u32::MAX, unit, weekdays: Vec::new(), mode: RepeatMode::Schedule, day: Some(31) };
            assert!(next_after(&rule, from) > from, "{unit:?} still moves forward without panicking");
        }
        assert!(next_after(&parse_rule("daily").unwrap().unwrap(), NaiveDate::MAX) == NaiveDate::MAX);
    }
    use crate::domain::day::{from_text, Day};
    use chrono::Weekday;

    fn d(text: &str) -> Day {
        from_text(text).unwrap()
    }

    fn rule(every: u32, unit: Unit, weekdays: &[Weekday], mode: RepeatMode) -> Rule {
        Rule { every, unit, weekdays: weekdays.to_vec(), mode, day: None }
    }

    #[test]
    fn monthly_day_round_trips_and_survives_short_months() {
        let rule = anchored(&parse_rule("monthly").unwrap().unwrap(), d("2026-01-31"));
        assert_eq!(to_text(&rule), "every 1 month on day 31");
        assert_eq!(parse_rule(&to_text(&rule)), Ok(Some(rule.clone())));
        assert_eq!(next_after(&rule, d("2026-01-31")), d("2026-02-28"));
        assert_eq!(next_after(&rule, d("2026-02-28")), d("2026-03-31"));
        assert!(parse_rule("after 3 days on day 4").is_err(), "only schedules by month or year have a day");
        let weekly = parse_rule("weekly").unwrap().unwrap();
        assert_eq!(anchored(&weekly, d("2026-01-31")), weekly);
    }

    #[test]
    fn parses_rule_forms() {
        use RepeatMode::*;
        use Unit::*;
        let cases: &[(&str, Rule)] = &[
            ("daily", rule(1, Day, &[], Schedule)),
            ("every day", rule(1, Day, &[], Schedule)),
            ("weekly", rule(1, Week, &[], Schedule)),
            ("Monthly", rule(1, Month, &[], Schedule)),
            ("yearly", rule(1, Year, &[], Schedule)),
            ("every 3 days", rule(3, Day, &[], Schedule)),
            ("every 2 weeks", rule(2, Week, &[], Schedule)),
            ("every 6 months", rule(6, Month, &[], Schedule)),
            ("every mon,thu", rule(1, Week, &[Weekday::Mon, Weekday::Thu], Schedule)),
            ("every monday and friday", rule(1, Week, &[Weekday::Mon, Weekday::Fri], Schedule)),
            ("weekdays", rule(1, Week, &[Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri], Schedule)),
            ("after 3 days", rule(3, Day, &[], AfterCompletion)),
            ("after 1 week", rule(1, Week, &[], AfterCompletion)),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_rule(text), Ok(Some(expected.clone())), "{text:?}");
            // The stored form parses back to the same rule.
            assert_eq!(parse_rule(&to_text(expected)), Ok(Some(expected.clone())), "round trip {text:?}");
        }
        for stop in ["none", "never", "stop", ""] {
            assert_eq!(parse_rule(stop), Ok(None), "{stop:?}");
        }
        for bad in ["every", "every 0 days", "every 2 fortnights", "sometimes"] {
            assert!(parse_rule(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn next_dates_for_each_unit() {
        use RepeatMode::Schedule;
        assert_eq!(next_after(&rule(3, Unit::Day, &[], Schedule), d("2026-10-10")), d("2026-10-13"));
        assert_eq!(next_after(&rule(2, Unit::Week, &[], Schedule), d("2026-10-10")), d("2026-10-24"));
        assert_eq!(next_after(&rule(1, Unit::Month, &[], Schedule), d("2026-01-31")), d("2026-02-28"), "clamped");
        assert_eq!(next_after(&rule(1, Unit::Month, &[], Schedule), d("2026-10-10")), d("2026-11-10"));
        assert_eq!(next_after(&rule(1, Unit::Year, &[], Schedule), d("2028-02-29")), d("2029-02-28"));
    }

    #[test]
    fn weekday_rules() {
        let r = rule(1, Unit::Week, &[Weekday::Mon, Weekday::Thu], RepeatMode::Schedule);
        assert_eq!(next_after(&r, d("2026-10-10")), d("2026-10-12"), "Sat → Mon");
        assert_eq!(next_after(&r, d("2026-10-12")), d("2026-10-15"), "Mon → Thu");
        assert_eq!(next_after(&r, d("2026-10-15")), d("2026-10-19"), "Thu → next Mon");
    }

    #[test]
    fn describes_rules() {
        assert_eq!(describe(&parse_rule("every 2 weeks").unwrap().unwrap()), "Every 2 weeks");
        assert_eq!(describe(&parse_rule("every mon,thu").unwrap().unwrap()), "Every Mon, Thu");
        assert_eq!(describe(&parse_rule("daily").unwrap().unwrap()), "Every day");
        assert_eq!(describe(&parse_rule("after 3 days").unwrap().unwrap()), "3 days after completion");
    }
}
