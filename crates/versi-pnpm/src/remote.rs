use std::time::Duration;

use versi_backend::{BackendError, RemoteVersion};

/// pnpm has no listing of every release with its LTS line, so read the
/// release index pnpm itself resolves versions against.
pub(crate) async fn fetch_remote_versions() -> Result<Vec<RemoteVersion>, BackendError> {
    let network_error = |details: String| BackendError::NetworkError {
        operation: "Node.js release index download",
        details,
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(versi_core::http::USER_AGENT)
        .build()
        .map_err(|error| network_error(error.to_string()))?;
    let releases = versi_core::fetch_release_index(&client)
        .await
        .map_err(|error| network_error(error.to_string()))?;

    Ok(releases
        .into_iter()
        .filter_map(|release| {
            Some(RemoteVersion {
                version: release.version.parse().ok()?,
                lts_codename: release.lts,
            })
        })
        .collect())
}
