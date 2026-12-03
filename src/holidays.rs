//! National holidays, fetched on request from Nager.Date (free, no key) with the system `curl`,
//! then kept in the database. Nothing is fetched until a country is chosen, and nothing ships
//! with omatodo.

use std::io::Read;
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::domain::day::{self, Day};

pub const API: &str = "https://date.nager.at/api/v3";

/// Maximum response body accepted from the holiday API (2 MiB).
const MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

pub fn valid_country_code(code: &str) -> bool {
    code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Fetches a URL's body. The app uses `curl_fetch`; tests pass a fake.
pub type Fetch = fn(&str) -> Result<String, String>;

#[derive(Deserialize)]
struct ApiHoliday {
    date: String,
    #[serde(rename = "localName")]
    local_name: String,
    global: bool,
}

#[derive(Deserialize)]
struct ApiCountry {
    #[serde(rename = "countryCode")]
    code: String,
    name: String,
}

/// National (`global`) holidays by local name, in date order.
pub fn parse_holidays(json: &str) -> Result<Vec<(Day, String)>, String> {
    let all: Vec<ApiHoliday> = serde_json::from_str(json).map_err(|e| format!("unexpected holiday data ({e})"))?;
    let mut days: Vec<(Day, String)> = all
        .into_iter()
        .filter(|h| h.global)
        .filter_map(|h| day::from_text(&h.date).map(|d| (d, h.local_name)))
        .collect();
    days.sort();
    days.dedup();
    Ok(days)
}

/// (code, name) of the countries the service knows, sorted by name.
pub fn parse_countries(json: &str) -> Result<Vec<(String, String)>, String> {
    let all: Vec<ApiCountry> = serde_json::from_str(json).map_err(|e| format!("unexpected country list ({e})"))?;
    let mut countries: Vec<(String, String)> = all
        .into_iter()
        .filter(|c| valid_country_code(&c.code))
        .map(|c| (c.code.to_ascii_uppercase(), c.name))
        .collect();
    countries.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(countries)
}

pub fn fetch_countries(fetch: Fetch) -> Result<Vec<(String, String)>, String> {
    parse_countries(&fetch(&format!("{API}/AvailableCountries"))?)
}

pub fn fetch_year(fetch: Fetch, country: &str, year: i32) -> Result<Vec<(Day, String)>, String> {
    if !valid_country_code(country) {
        return Err(format!("invalid country code {country:?}"));
    }
    let code = country.to_ascii_uppercase();
    parse_holidays(&fetch(&format!("{API}/PublicHolidays/{year}/{code}"))?)
}

/// `curl -sfL` locked to HTTPS with bounded redirects and size, retried once over IPv4 on connect errors.
pub fn curl_fetch(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") || url.chars().any(char::is_control) {
        return Err("refusing to fetch non-HTTPS URL".to_string());
    }
    let run = |extra: &[&str]| -> Result<String, (Option<i32>, String)> {
        let mut child = Command::new("curl")
            .args([
                "-sfL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-redirs",
                "5",
                "--connect-timeout",
                "5",
                "--max-time",
                "15",
                "--max-filesize",
                "2097152",
            ])
            .args(extra)
            .arg("--")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| (None, "holidays need curl, which was not found".to_string()))?;
        let mut buf = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            let _ = stdout.take(MAX_RESPONSE_BYTES + 1).read_to_end(&mut buf);
        }
        let status = child
            .wait()
            .map_err(|_| (None, "could not wait for curl".to_string()))?;
        if buf.len() as u64 > MAX_RESPONSE_BYTES {
            return Err((None, "the holiday service sent too much data".to_string()));
        }
        if status.success() {
            String::from_utf8(buf).map_err(|_| (None, "the holiday service sent unreadable text".to_string()))
        } else {
            let code = status.code();
            Err((code, format!("could not reach the holiday service (curl exit {})", code.unwrap_or(-1))))
        }
    };
    match run(&[]) {
        Ok(body) => Ok(body),
        // Retry over IPv4 only for network/connection/timeout errors (curl exit 6, 7, 28, 52, 56).
        Err((Some(6 | 7 | 28 | 52 | 56), _)) => run(&["-4"]).map_err(|(_, msg)| msg),
        Err((_, msg)) => Err(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITALY: &str = r#"[
        {"date":"2026-01-01","localName":"Capodanno","name":"New Year's Day","countryCode":"IT","fixed":false,"global":true,"counties":null,"launchYear":null,"types":["Public"]},
        {"date":"2026-06-24","localName":"San Giovanni","name":"St John","countryCode":"IT","fixed":false,"global":false,"counties":["IT-FI"],"launchYear":null,"types":["Public"]},
        {"date":"2026-12-25","localName":"Natale","name":"Christmas Day","countryCode":"IT","fixed":false,"global":true,"counties":null,"launchYear":null,"types":["Public"]}
    ]"#;

    #[test]
    fn parses_national_holidays_only() {
        let days = parse_holidays(ITALY).unwrap();
        assert_eq!(
            days,
            [(day::from_text("2026-01-01").unwrap(), "Capodanno".to_string()), (day::from_text("2026-12-25").unwrap(), "Natale".to_string())]
        );
        assert!(parse_holidays("<html>busy</html>").unwrap_err().contains("holiday"));
    }

    #[test]
    fn parses_countries_sorted_by_name() {
        let json = r#"[{"countryCode":"IT","name":"Italy"},{"countryCode":"AD","name":"Andorra"}]"#;
        assert_eq!(parse_countries(json).unwrap(), [("AD".to_string(), "Andorra".to_string()), ("IT".to_string(), "Italy".to_string())]);
        assert!(parse_countries("").is_err());
    }

    #[test]
    fn rejects_invalid_country_codes_and_non_https_urls() {
        for bad in ["", "U", "USA", "U1", "../etc", "D/"] {
            assert!(fetch_year(|_| Ok("[]".into()), bad, 2026).is_err(), "country {bad:?} must be rejected");
        }
        assert!(fetch_year(|_| Ok("[]".into()), "de", 2026).is_ok());
        assert!(curl_fetch("http://example.com").is_err());
        assert!(curl_fetch("file:///etc/passwd").is_err());
    }
}
