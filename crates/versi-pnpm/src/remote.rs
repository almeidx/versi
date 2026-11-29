use std::time::Duration;

use serde::Deserialize;
use versi_backend::{BackendError, RemoteVersion};

const INDEX_URL: &str = "https://nodejs.org/dist/index.json";

#[derive(Deserialize)]
struct Release {
    version: String,
    /// `false`, or the codename of the LTS line.
    lts: serde_json::Value,
}

/// pnpm has no listing of every release with its LTS line, so read the
/// release index pnpm itself resolves versions against.
pub(crate) async fn fetch_remote_versions() -> Result<Vec<RemoteVersion>, BackendError> {
    let network_error = |error: reqwest::Error| BackendError::NetworkError {
        operation: "Node.js release index download",
        details: error.to_string(),
    };

    let releases: Vec<Release> = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(versi_core::http::USER_AGENT)
        .build()
        .map_err(network_error)?
        .get(INDEX_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(network_error)?
        .json()
        .await
        .map_err(network_error)?;

    Ok(remote_versions(releases))
}

fn remote_versions(releases: Vec<Release>) -> Vec<RemoteVersion> {
    releases
        .into_iter()
        .filter_map(|release| {
            Some(RemoteVersion {
                version: release.version.parse().ok()?,
                lts_codename: release.lts.as_str().map(str::to_string),
                is_latest: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_index_entries_keep_their_lts_codename() {
        let releases = serde_json::from_str(
            r#"[
                {"version": "v23.1.0", "date": "2024-10-24", "lts": false, "security": false},
                {"version": "v22.11.0", "date": "2024-10-29", "lts": "Jod", "security": false}
            ]"#,
        )
        .unwrap();

        let versions: Vec<_> = remote_versions(releases)
            .into_iter()
            .map(|release| (release.version.to_string(), release.lts_codename))
            .collect();

        assert_eq!(
            versions,
            [
                ("v23.1.0".to_string(), None),
                ("v22.11.0".to_string(), Some("Jod".to_string())),
            ]
        );
    }
}
