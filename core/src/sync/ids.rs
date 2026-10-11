//! Global ids: 128 random bits in base58 for items, and ids derived from content where two devices
//! must agree without talking (a tag is its name; a repeat's copy is its template and day).

use sha2::{Digest, Sha256};

use crate::domain::day::{self, Day};

const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// `bytes` in base58 (the Bitcoin alphabet; leading zero bytes become '1').
pub fn base58(bytes: &[u8]) -> String {
    let zeros = bytes.iter().take_while(|&&b| b == 0).count();
    // Base-58 digits, least significant first.
    let mut digits: Vec<u8> = Vec::with_capacity(bytes.len() * 138 / 100 + 1);
    for &byte in &bytes[zeros..] {
        let mut carry = byte as u32;
        for digit in digits.iter_mut() {
            carry += (*digit as u32) << 8;
            *digit = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut text = "1".repeat(zeros);
    text.extend(digits.iter().rev().map(|&d| ALPHABET[d as usize] as char));
    text
}

/// A short id derived from `text` (base58 of 16 bytes of its SHA-256).
pub fn hashed(text: &str) -> String {
    base58(&Sha256::digest(text.as_bytes())[..16])
}

/// A new random id.
pub fn new_uid() -> String {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).expect("the system's random source");
    base58(&bytes)
}

/// The id of the tag called `name` (any case).
pub fn tag_uid(name: &str) -> String {
    hashed(&format!("tag:{}", name.to_lowercase()))
}

/// The id of a checklist item copied from the template's item `item` into the copy `instance`.
pub fn checklist_copy_uid(instance: &str, item: &str) -> String {
    hashed(&format!("checklist:{instance}:{item}"))
}

/// The id of the copy a repeat template makes for `day`.
pub fn instance_uid(template: &str, day: Day) -> String {
    hashed(&format!("instance:{template}:{}", day::to_text(day)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base58_matches_known_vectors() {
        assert_eq!(base58(b""), "");
        assert_eq!(base58(&[0]), "1");
        assert_eq!(base58(b"Hello World!"), "2NEpo7TZRRrLZSi2U");
        assert_eq!(base58(&[0x00, 0x00, 0x00, 0x28, 0x7f, 0xb4, 0xcd]), "111233QC4");
    }

    #[test]
    fn uids_are_random_and_short() {
        let (a, b) = (new_uid(), new_uid());
        assert_ne!(a, b);
        assert!(a.len() <= 22 && a.len() >= 16, "{a}");
        assert!(a.bytes().all(|c| ALPHABET.contains(&c)));
    }

    #[test]
    fn tag_uid_ignores_case() {
        assert_eq!(tag_uid("Errands"), tag_uid("errands"));
        assert_ne!(tag_uid("errands"), tag_uid("calls"));
        assert_ne!(tag_uid("errands"), instance_uid("errands", crate::domain::day::from_text("2026-10-11").unwrap()));
    }

    #[test]
    fn instance_uid_is_stable() {
        let day = crate::domain::day::from_text("2026-10-11").unwrap();
        assert_eq!(instance_uid("Abc", day), instance_uid("Abc", day));
        assert_ne!(instance_uid("Abc", day), instance_uid("Abc", day.succ_opt().unwrap()));
        assert_ne!(instance_uid("Abc", day), instance_uid("Abd", day));
    }
}
