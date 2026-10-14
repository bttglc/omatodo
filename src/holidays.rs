//! National holidays, fetched on request from Nager.Date (free, no key) with the system `curl`,
//! then kept in the database. Nothing is fetched until a country is chosen, and nothing ships
//! with omatodo.

use std::process::Command;

use serde::Deserialize;

use crate::domain::day::{self, Day};

pub const API: &str = "https://date.nager.at/api/v3";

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
    let mut countries: Vec<(String, String)> = all.into_iter().map(|c| (c.code, c.name)).collect();
    countries.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(countries)
}

pub fn fetch_countries(fetch: Fetch) -> Result<Vec<(String, String)>, String> {
    parse_countries(&fetch(&format!("{API}/AvailableCountries"))?)
}

pub fn fetch_year(fetch: Fetch, country: &str, year: i32) -> Result<Vec<(Day, String)>, String> {
    parse_holidays(&fetch(&format!("{API}/PublicHolidays/{year}/{country}"))?)
}

/// `curl -sfL --max-time 15`, retried once over IPv4 (some networks have no IPv6 route).
pub fn curl_fetch(url: &str) -> Result<String, String> {
    let run = |extra: &[&str]| -> Result<String, String> {
        let output = Command::new("curl")
            .args(["-sfL", "--max-time", "15"])
            .args(extra)
            .arg(url)
            .output()
            .map_err(|_| "holidays need curl, which was not found".to_string())?;
        if output.status.success() {
            String::from_utf8(output.stdout).map_err(|_| "the holiday service sent unreadable text".to_string())
        } else {
            Err(format!("could not reach the holiday service (curl exit {})", output.status.code().unwrap_or(-1)))
        }
    };
    run(&[]).or_else(|_| run(&["-4"]))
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
}
