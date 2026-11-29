use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

use crate::http::error_body_snippet;

const SCHEDULE_URL: &str = "https://raw.githubusercontent.com/nodejs/Release/main/schedule.json";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VersionSchedule {
    pub start: String,
    pub lts: Option<String>,
    pub maintenance: Option<String>,
    pub end: String,
    pub codename: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseSchedule {
    pub versions: HashMap<u32, VersionSchedule>,
}

#[derive(Debug, Error)]
pub enum ScheduleError {
    #[error("failed to fetch release schedule: {0}")]
    Request(#[source] reqwest::Error),
    #[error("failed to fetch release schedule: HTTP {status}{body_snippet}")]
    HttpStatus {
        status: reqwest::StatusCode,
        body_snippet: String,
    },
    #[error("failed to parse release schedule: {0}")]
    Parse(#[source] reqwest::Error),
}

impl ReleaseSchedule {
    #[must_use]
    pub fn is_active(&self, major: u32) -> bool {
        let Some(schedule) = self.versions.get(&major) else {
            return major >= 18;
        };

        let Ok(end_date) = NaiveDate::parse_from_str(&schedule.end, "%Y-%m-%d") else {
            return true;
        };

        end_date > chrono::Utc::now().date_naive()
    }
}

/// Fetch and parse the Node.js release schedule.
///
/// # Errors
/// Returns an error when the schedule cannot be downloaded or deserialized.
pub async fn fetch_release_schedule(
    client: &reqwest::Client,
) -> Result<ReleaseSchedule, ScheduleError> {
    let response = client
        .get(SCHEDULE_URL)
        .header("User-Agent", crate::http::USER_AGENT)
        .send()
        .await
        .map_err(ScheduleError::Request)?;

    let status = response.status();
    if !status.is_success() {
        return Err(ScheduleError::HttpStatus {
            status,
            body_snippet: error_body_snippet(response).await,
        });
    }

    let raw: HashMap<String, VersionSchedule> =
        response.json().await.map_err(ScheduleError::Parse)?;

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
    fn is_active_uses_end_date_and_falls_back_to_major_for_unknown_versions() {
        let schedule = ReleaseSchedule {
            versions: HashMap::from([(
                16,
                VersionSchedule {
                    start: "2021-04-20".to_string(),
                    lts: Some("2021-10-26".to_string()),
                    maintenance: Some("2022-10-18".to_string()),
                    end: "2023-09-11".to_string(),
                    codename: Some("Gallium".to_string()),
                },
            )]),
        };

        assert!(!schedule.is_active(16));
        assert!(schedule.is_active(99));
        assert!(!schedule.is_active(10));
    }
}
