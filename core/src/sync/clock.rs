//! Stamps: a hybrid logical clock. A stamp is wall-clock milliseconds, a counter for changes within
//! the same millisecond, and the device; a device never stamps lower than anything it has seen, so
//! an edit made after seeing a change always wins over it, whatever the clocks say.

use std::fmt;
use std::str::FromStr;

/// One day in milliseconds: a stamp further ahead than this of the local clock is reported.
pub const FAR_AHEAD_MS: i64 = 86_400_000;

/// When a change was made. Ordered by `ms`, `counter`, `device`, then `derived`: an automatic
/// consequence sorts just after its cause and before any later edit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    pub ms: i64,
    pub counter: u32,
    pub device: String,
    pub derived: bool,
}

impl fmt::Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}{}", self.ms, self.counter, self.device, if self.derived { ".d" } else { "" })
    }
}

impl FromStr for Stamp {
    type Err = String;
    fn from_str(text: &str) -> Result<Stamp, String> {
        let bad = || format!("not a stamp: {text:?}");
        let parts: Vec<&str> = text.split('.').collect();
        let derived = match parts.len() {
            3 => false,
            4 if parts[3] == "d" => true,
            _ => return Err(bad()),
        };
        if parts[2].is_empty() {
            return Err(bad());
        }
        Ok(Stamp {
            ms: parts[0].parse().map_err(|_| bad())?,
            counter: parts[1].parse().map_err(|_| bad())?,
            device: parts[2].to_string(),
            derived,
        })
    }
}

// In files a stamp is its text, `ms.counter.device[.d]`.
impl serde::Serialize for Stamp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Stamp {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Stamp, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// This device's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hlc {
    pub last: Stamp,
    pub device: String,
}

impl Hlc {
    pub fn new(device: &str, last: Option<Stamp>) -> Hlc {
        let last = last.unwrap_or(Stamp { ms: 0, counter: 0, device: device.to_string(), derived: false });
        Hlc { last, device: device.to_string() }
    }

    /// The stamp for a change made now.
    pub fn next(&mut self, wall_ms: i64) -> Stamp {
        let (ms, counter) = if wall_ms > self.last.ms {
            (wall_ms, 0)
        } else if self.last.counter == u32::MAX {
            // At the very end of time there is no later millisecond: stay on the last stamp.
            match self.last.ms.checked_add(1) {
                Some(ms) => (ms, 0),
                None => (self.last.ms, u32::MAX),
            }
        } else {
            (self.last.ms, self.last.counter + 1)
        };
        self.last = Stamp { ms, counter, device: self.device.clone(), derived: false };
        self.last.clone()
    }

    /// Takes in a stamp seen in another device's change.
    pub fn observe(&mut self, seen: &Stamp) {
        if (seen.ms, seen.counter) >= (self.last.ms, self.last.counter) {
            self.last = Stamp { ms: seen.ms, counter: seen.counter, device: self.device.clone(), derived: false };
        }
    }
}

/// The stamp of an automatic change caused by the change stamped `cause`.
pub fn derived_from(cause: &Stamp) -> Stamp {
    Stamp { derived: true, ..cause.clone() }
}

/// Whether a device's wall clock (`their_ms`, from its device file) is set far ahead of this one's
/// (shown as a warning). Stamps can't tell: devices that saw that clock's changes stamp after them.
pub fn is_far_ahead(their_ms: i64, wall_ms: i64) -> bool {
    their_ms > wall_ms.saturating_add(FAR_AHEAD_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OCT_11: i64 = 1_791_676_800_000;

    #[test]
    fn stamps_print_and_read_back() {
        let s = Stamp { ms: OCT_11, counter: 3, device: "Laptop1".into(), derived: false };
        assert_eq!(s.to_string(), "1791676800000.3.Laptop1");
        assert_eq!("1791676800000.3.Laptop1".parse::<Stamp>(), Ok(s.clone()));
        let d = derived_from(&s);
        assert_eq!(d.to_string(), "1791676800000.3.Laptop1.d");
        assert_eq!(d.to_string().parse::<Stamp>(), Ok(d));
        assert!("nonsense".parse::<Stamp>().is_err());
    }

    #[test]
    fn a_stamp_at_the_end_of_time_never_overflows() {
        let mut clock = Hlc::new("A", None);
        let last = Stamp { ms: i64::MAX, counter: u32::MAX, device: "Z".into(), derived: false };
        clock.observe(&last);
        let next = clock.next(OCT_11);
        assert!((next.ms, next.counter) >= (last.ms, last.counter), "never lower than what was seen: {next}");
    }

    #[test]
    fn stamps_never_go_backward() {
        let mut clock = Hlc::new("A", None);
        let first = clock.next(OCT_11);
        let second = clock.next(OCT_11 - 60_000);
        assert!(second > first, "the wall clock went back a minute");
        let third = clock.next(OCT_11);
        assert!(third > second);
        assert_eq!(first.device, "A");
    }

    #[test]
    fn restart_continues_from_the_saved_stamp() {
        let mut clock = Hlc::new("A", None);
        let saved = clock.next(OCT_11);
        let mut again = Hlc::new("A", Some(saved.clone()));
        assert!(again.next(OCT_11 - 1) > saved);
    }

    #[test]
    fn observed_stamp_raises_the_clock() {
        let mut clock = Hlc::new("A", None);
        clock.observe(&Stamp { ms: OCT_11 + 5_000, counter: 9, device: "B".into(), derived: false });
        let mine = clock.next(OCT_11);
        assert!(mine > Stamp { ms: OCT_11 + 5_000, counter: 9, device: "B".into(), derived: false });
        assert_eq!(mine.device, "A");
    }

    #[test]
    fn edits_after_a_wrong_clock_still_win() {
        // A phone set to 2030 edits; a laptop that has seen it edits the same field after it.
        let year_2030 = Stamp { ms: OCT_11 + 4 * 365 * 86_400_000, counter: 0, device: "Phone".into(), derived: false };
        let mut laptop = Hlc::new("Laptop", None);
        laptop.observe(&year_2030);
        assert!(laptop.next(OCT_11) > year_2030);
        assert!(is_far_ahead(year_2030.ms, OCT_11), "the phone's clock is reported");
        assert!(!is_far_ahead(OCT_11 + 60_000, OCT_11), "a minute apart is normal");
    }

    #[test]
    fn derived_sorts_after_cause_before_next_edit() {
        let mut clock = Hlc::new("A", None);
        let cause = clock.next(OCT_11);
        let consequence = derived_from(&cause);
        let later = clock.next(OCT_11);
        assert!(cause < consequence && consequence < later);
        assert!(consequence.derived);
    }
}
