//! Calendar days. A `Day` is a local calendar date with no time or zone.

pub type Day = chrono::NaiveDate;

/// Storage form: `YYYY-MM-DD`.
pub fn to_text(day: Day) -> String {
    day.format("%Y-%m-%d").to_string()
}

pub fn from_text(text: &str) -> Option<Day> {
    let b = text.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b[0..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    if year < 1 {
        return None;
    }
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    chrono::NaiveDate::from_ymd_opt(year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_text_round_trip() {
        let d = from_text("2026-10-09").unwrap();
        assert_eq!(to_text(d), "2026-10-09");
    }

    #[test]
    fn day_from_text_rejects_garbage() {
        assert_eq!(from_text("tomorrow"), None);
        assert_eq!(from_text("2026-13-01"), None);
        assert_eq!(from_text(""), None);
    }
}
