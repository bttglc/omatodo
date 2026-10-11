//! Calendar days. A `Day` is a local calendar date with no time or zone.

pub type Day = chrono::NaiveDate;

/// Storage form: `YYYY-MM-DD`.
pub fn to_text(day: Day) -> String {
    day.format("%Y-%m-%d").to_string()
}

pub fn from_text(text: &str) -> Option<Day> {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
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
