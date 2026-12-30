use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::http::{FetchError, get_json};

const SCHEDULE_URL: &str = "https://raw.githubusercontent.com/nodejs/Release/main/schedule.json";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VersionSchedule {
    /// The line's first release. From Node.js 27 on, alpha releases come out before it.
    pub start: Option<String>,
    pub lts: Option<String>,
    pub maintenance: Option<String>,
    pub end: String,
    pub codename: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseSchedule {
    pub versions: HashMap<u32, VersionSchedule>,
}

impl ReleaseSchedule {
    /// Whether the release line still receives fixes on `today`. The schedule lists every line
    /// that was ever released, so one it does not know is newer than the schedule and counts
    /// as active.
    #[must_use]
    pub fn is_active(&self, major: u32, today: NaiveDate) -> bool {
        let Some(schedule) = self.versions.get(&major) else {
            return self.versions.keys().all(|known| major > *known);
        };

        let Ok(end_date) = NaiveDate::parse_from_str(&schedule.end, "%Y-%m-%d") else {
            return true;
        };

        end_date > today
    }
}

/// Fetch and parse the Node.js release schedule.
///
/// # Errors
/// Returns an error when the schedule cannot be downloaded or deserialized.
pub async fn fetch_release_schedule(
    client: &reqwest::Client,
) -> Result<ReleaseSchedule, FetchError> {
    let raw: HashMap<String, VersionSchedule> = get_json(client, SCHEDULE_URL).await?;

    let versions = raw
        .into_iter()
        .filter_map(|(key, value)| Some((key.trim_start_matches('v').parse().ok()?, value)))
        .collect();

    Ok(ReleaseSchedule { versions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_active_uses_end_date_and_treats_lines_newer_than_the_schedule_as_active() {
        let schedule = ReleaseSchedule {
            versions: HashMap::from([(
                16,
                VersionSchedule {
                    start: Some("2021-04-20".to_string()),
                    lts: Some("2021-10-26".to_string()),
                    maintenance: Some("2022-10-18".to_string()),
                    end: "2023-09-11".to_string(),
                    codename: Some("Gallium".to_string()),
                },
            )]),
        };

        let before_end = NaiveDate::from_ymd_opt(2023, 9, 10).unwrap();
        let at_end = NaiveDate::from_ymd_opt(2023, 9, 11).unwrap();
        assert!(schedule.is_active(16, before_end));
        assert!(!schedule.is_active(16, at_end));
        assert!(schedule.is_active(99, at_end));
        assert!(!schedule.is_active(10, before_end));
    }
}
