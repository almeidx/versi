use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

use crate::http::error_body_snippet;

const INDEX_URL: &str = "https://nodejs.org/dist/index.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionMeta {
    pub date: String,
    pub security: bool,
    pub npm: Option<String>,
    pub v8: Option<String>,
    pub openssl: Option<String>,
}

#[derive(Deserialize)]
struct RawEntry {
    version: String,
    date: String,
    #[serde(default)]
    security: bool,
    npm: Option<String>,
    v8: Option<String>,
    openssl: Option<String>,
}

#[derive(Debug, Error)]
pub enum MetadataError {
    #[error("failed to fetch version metadata: {0}")]
    Request(#[source] reqwest::Error),
    #[error("failed to fetch version metadata: HTTP {status}{body_snippet}")]
    HttpStatus {
        status: reqwest::StatusCode,
        body_snippet: String,
    },
    #[error("failed to parse version metadata: {0}")]
    Parse(#[source] reqwest::Error),
}

/// Fetch Node.js version metadata from `nodejs.org`.
///
/// # Errors
/// Returns an error when the remote metadata cannot be fetched or parsed.
pub async fn fetch_version_metadata(
    client: &reqwest::Client,
) -> Result<HashMap<String, VersionMeta>, MetadataError> {
    let response = client
        .get(INDEX_URL)
        .header("User-Agent", crate::http::USER_AGENT)
        .send()
        .await
        .map_err(MetadataError::Request)?;

    let status = response.status();
    if !status.is_success() {
        return Err(MetadataError::HttpStatus {
            status,
            body_snippet: error_body_snippet(response).await,
        });
    }

    let entries: Vec<RawEntry> = response.json().await.map_err(MetadataError::Parse)?;

    Ok(entries
        .into_iter()
        .map(|entry| {
            (
                entry.version,
                VersionMeta {
                    date: entry.date,
                    security: entry.security,
                    npm: entry.npm,
                    v8: entry.v8,
                    openssl: entry.openssl,
                },
            )
        })
        .collect())
}
