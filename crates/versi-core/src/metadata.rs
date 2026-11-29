use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

use crate::http::{FetchError, get_json};

const RELEASE_INDEX_URL: &str = "https://nodejs.org/dist/index.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionMeta {
    pub date: String,
    #[serde(default)]
    pub security: bool,
    pub npm: Option<String>,
    pub v8: Option<String>,
    pub openssl: Option<String>,
}

/// One Node.js release, as nodejs.org lists it.
#[derive(Debug, Deserialize)]
pub struct IndexEntry {
    /// With its `v` prefix: `v22.1.0`.
    pub version: String,
    /// The codename of the release's LTS line, if it is on one.
    #[serde(deserialize_with = "lts_codename")]
    pub lts: Option<String>,
    #[serde(flatten)]
    pub meta: VersionMeta,
}

/// The index has `false` for releases outside an LTS line and the codename otherwise.
fn lts_codename<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lts {
        Codename(String),
        NotLts(serde::de::IgnoredAny),
    }

    Ok(match Lts::deserialize(deserializer)? {
        Lts::Codename(codename) => Some(codename),
        Lts::NotLts(serde::de::IgnoredAny) => None,
    })
}

/// Fetch every Node.js release from nodejs.org.
///
/// # Errors
/// Returns an error when the release index cannot be fetched or parsed.
pub async fn fetch_release_index(client: &reqwest::Client) -> Result<Vec<IndexEntry>, FetchError> {
    get_json(client, RELEASE_INDEX_URL).await
}

/// Fetch the metadata of every Node.js release, keyed by version (`v22.1.0`).
///
/// # Errors
/// Returns an error when the release index cannot be fetched or parsed.
pub async fn fetch_version_metadata(
    client: &reqwest::Client,
) -> Result<HashMap<String, VersionMeta>, FetchError> {
    Ok(fetch_release_index(client)
        .await?
        .into_iter()
        .map(|entry| (entry.version, entry.meta))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::IndexEntry;

    #[test]
    fn index_entries_read_the_lts_codename_and_the_release_details() {
        let entries: Vec<IndexEntry> = serde_json::from_str(
            r#"[
                {"version": "v23.1.0", "date": "2024-10-24", "files": [], "npm": "10.9.0", "lts": false, "security": false},
                {"version": "v22.11.0", "date": "2024-10-29", "lts": "Jod", "security": true}
            ]"#,
        )
        .unwrap();

        assert_eq!(entries[0].lts, None);
        assert_eq!(entries[0].meta.npm.as_deref(), Some("10.9.0"));
        assert_eq!(entries[1].lts.as_deref(), Some("Jod"));
        assert!(entries[1].meta.security);
        assert_eq!(entries[1].meta.date, "2024-10-29");
    }
}
