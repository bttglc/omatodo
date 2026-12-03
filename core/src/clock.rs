//! Wall clock with an optional `OMATODO_NOW` override for trying out day changes.

use chrono::{DateTime, Duration, Local, NaiveDateTime};

pub const OVERRIDE_VAR: &str = "OMATODO_NOW";

/// Real time shifted by a fixed amount (zero unless overridden).
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    shift: Duration,
}

impl Clock {
    pub fn real() -> Clock {
        Clock { shift: Duration::zero() }
    }

    /// A clock that reads `start` now and keeps ticking in real time.
    pub fn starting_at(start: NaiveDateTime) -> Clock {
        let resolved = start
            .and_local_timezone(Local)
            .earliest()
            .or_else(|| (start + Duration::hours(1)).and_local_timezone(Local).earliest())
            .unwrap_or_else(Local::now);
        Clock { shift: resolved - Local::now() }
    }

    pub fn from_env() -> Result<Clock, String> {
        match std::env::var(OVERRIDE_VAR) {
            Ok(text) => Ok(Clock::starting_at(parse_override(&text)?)),
            Err(std::env::VarError::NotPresent) => Ok(Clock::real()),
            Err(std::env::VarError::NotUnicode(_)) => Err(format!("{OVERRIDE_VAR} is not valid UTF-8")),
        }
    }

    pub fn now(&self) -> DateTime<Local> {
        Local::now() + self.shift
    }
}

pub fn parse_override(text: &str) -> Result<NaiveDateTime, String> {
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%dT%H:%M")
        .map_err(|_| format!("{OVERRIDE_VAR} must look like 2026-10-12T09:00 (got {text:?})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, Timelike};

    #[test]
    fn clock_override_parses() {
        let parsed = parse_override("2026-10-12T09:00").unwrap();
        assert_eq!(parsed, NaiveDate::from_ymd_opt(2026, 10, 12).unwrap().and_hms_opt(9, 0, 0).unwrap());
        assert!(parse_override("2026-10-12").unwrap_err().contains("OMATODO_NOW"));
        assert!(parse_override("soon").is_err());
    }

    #[test]
    fn overridden_clock_starts_at_override_and_keeps_running() {
        let start = parse_override("2026-10-12T09:00").unwrap();
        let clock = Clock::starting_at(start);
        let now = clock.now();
        assert_eq!(now.date_naive(), start.date());
        assert_eq!((now.hour(), now.minute()), (9, 0));
    }

    #[test]
    fn real_clock_is_close_to_system_time() {
        let diff = (Clock::real().now() - chrono::Local::now()).num_seconds().abs();
        assert!(diff < 2);
    }
}
