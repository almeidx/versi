use semver::Version;
use serde::Deserialize;
use thiserror::Error;

use crate::http::{USER_AGENT, error_body_snippet};

const GITHUB_REPO: &str = "almeidx/versi";

#[derive(Debug, Clone)]
pub struct AppUpdate {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
    pub download_size: Option<u64>,
    pub download_sha256: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BackendUpdate {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("failed to check for app update: {0}")]
    Request(#[source] reqwest::Error),
    #[error("app update check failed with HTTP {status}{body_snippet}")]
    HttpStatus {
        status: reqwest::StatusCode,
        body_snippet: String,
    },
    #[error("failed to parse app update response: {0}")]
    Parse(#[source] reqwest::Error),
}

fn asset_name(version: &str) -> Option<String> {
    let (platform, extension) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => ("macos-arm64", "zip"),
        ("macos", "x86_64") => ("macos-x64", "zip"),
        ("linux", "x86_64") => ("linux-x64", "zip"),
        ("linux", "aarch64") => ("linux-arm64", "zip"),
        ("windows", "x86_64") => ("windows-x64", "msi"),
        _ => return None,
    };
    Some(format!("versi-{version}-{platform}.{extension}"))
}

async fn fetch_latest_release(
    client: &reqwest::Client,
    repo: &str,
) -> Result<reqwest::Response, UpdateError> {
    client
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .header("User-Agent", USER_AGENT)
        .send()
        .await
        .map_err(UpdateError::Request)
}

/// Check GitHub releases for a newer Versi version.
///
/// # Errors
/// Returns an error when the update API request fails or the release response
/// cannot be parsed.
pub async fn check_for_update(
    client: &reqwest::Client,
    current_version: &str,
) -> Result<Option<AppUpdate>, UpdateError> {
    let response = fetch_latest_release(client, GITHUB_REPO).await?;

    let status = response.status();
    if !status.is_success() {
        return Err(UpdateError::HttpStatus {
            status,
            body_snippet: error_body_snippet(response).await,
        });
    }

    let release: GitHubRelease = response.json().await.map_err(UpdateError::Parse)?;

    let latest = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let current = current_version.strip_prefix('v').unwrap_or(current_version);

    if !is_newer_version(latest, current) {
        return Ok(None);
    }

    // The download is only offered together with a digest to verify it against.
    let download = asset_name(latest)
        .and_then(|expected| release.assets.iter().find(|asset| asset.name == expected))
        .and_then(|asset| Some((asset, parse_sha256_digest(asset.digest.as_deref()?)?)));

    Ok(Some(AppUpdate {
        current_version: current.to_string(),
        latest_version: latest.to_string(),
        download_url: download
            .as_ref()
            .map(|(asset, _)| asset.browser_download_url.clone()),
        download_size: download.as_ref().map(|(asset, _)| asset.size),
        download_sha256: download.map(|(_, digest)| digest),
        release_url: release.html_url,
        release_notes: release.body,
    }))
}

/// Fetch the latest GitHub release for a backend's repository and return
/// update metadata when a newer version is available.
///
/// A non-success status (e.g. rate-limited or repo not found) is treated as
/// "no update available" rather than a failure.
///
/// # Errors
/// Returns an error when the HTTP request itself fails or the successful
/// response body cannot be deserialized.
pub async fn check_github_backend_update(
    client: &reqwest::Client,
    repo: &str,
    current_version: &str,
) -> Result<Option<BackendUpdate>, UpdateError> {
    let response = fetch_latest_release(client, repo).await?;

    if !response.status().is_success() {
        return Ok(None);
    }

    let release = response.json().await.map_err(UpdateError::Parse)?;

    Ok(backend_update_from_release(release, current_version))
}

fn backend_update_from_release(
    release: GitHubRelease,
    current_version: &str,
) -> Option<BackendUpdate> {
    let latest = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    let current = current_version.strip_prefix('v').unwrap_or(current_version);

    is_newer_version(latest, current).then(|| BackendUpdate {
        current_version: current.to_string(),
        latest_version: latest.to_string(),
        release_url: release.html_url,
    })
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Parses a semver version, also accepting a missing minor or patch component
/// (`1`, `1.2-beta`).
fn parse_semver(version: &str) -> Option<Version> {
    if let Ok(parsed) = Version::parse(version) {
        return Some(parsed);
    }

    let (core, suffix) = version.split_at(version.find(['-', '+']).unwrap_or(version.len()));
    let mut parts = core.split('.').map(|part| part.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten();
    let patch = parts.next().flatten();

    if parts.next().is_some() || (minor.is_none() && patch.is_some()) {
        return None;
    }

    let (minor, patch) = (minor.unwrap_or(0), patch.unwrap_or(0));
    Version::parse(&format!("{major}.{minor}.{patch}{suffix}")).ok()
}

fn parse_sha256_digest(digest: &str) -> Option<String> {
    let (algorithm, hash) = digest.split_once(':')?;
    if !algorithm.eq_ignore_ascii_case("sha256") {
        return None;
    }
    if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    Some(hash.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag_name: &str) -> GitHubRelease {
        GitHubRelease {
            tag_name: tag_name.to_string(),
            html_url: "https://example.com".to_string(),
            body: None,
            assets: vec![],
        }
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(is_newer_version("1.1.0", "1.0.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(is_newer_version("1.2", "1.1.9"));
        assert!(is_newer_version("1", "0.99.0"));
        assert!(is_newer_version("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.2", "1.2.0"));
        assert!(!is_newer_version("1.0.0-beta.2", "1.0.0-beta.10"));
        assert!(!is_newer_version("1.0.0", "1.0.1"));
        assert!(!is_newer_version("0.9.0", "1.0.0"));
        assert!(!is_newer_version("nightly", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "nightly"));
        assert!(!is_newer_version("rc-test", "abc"));
    }

    #[test]
    fn parse_semver_preserves_prerelease_suffix() {
        let v = parse_semver("2-rc.1").unwrap();
        assert_eq!((v.major, v.minor, v.patch), (2, 0, 0));
        assert!(!v.pre.is_empty());
    }

    #[test]
    fn parse_semver_rejects_too_many_parts() {
        assert!(parse_semver("1.2.3.4").is_none());
    }

    #[test]
    fn parse_sha256_digest_lowercases_output() {
        let parsed = parse_sha256_digest(
            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        );
        assert_eq!(
            parsed.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
    }

    #[test]
    fn parse_sha256_digest_rejects_invalid_values() {
        assert!(parse_sha256_digest("sha1:abc").is_none());
        assert!(parse_sha256_digest("sha256:not-hex").is_none());
        assert!(parse_sha256_digest("sha256:abcd").is_none());
        assert!(parse_sha256_digest("sha256").is_none());
    }

    #[test]
    fn backend_update_from_release_returns_none_when_same() {
        assert!(backend_update_from_release(release("v1.5.0"), "1.5.0").is_none());
    }

    #[test]
    fn backend_update_from_release_strips_v_prefix_from_both_sides() {
        let info = backend_update_from_release(release("v3.0.0"), "v2.0.0").unwrap();
        assert_eq!(info.current_version, "2.0.0");
        assert_eq!(info.latest_version, "3.0.0");
    }
}
