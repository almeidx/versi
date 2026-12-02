use semver::Version;
use serde::Deserialize;

use crate::http::{FetchError, get_json};

/// Versi's own repository on GitHub, as `owner/name`.
pub const GITHUB_REPO: &str = "almeidx/versi";

/// Whether new versions of Versi arrive through the system's package manager, from the repository
/// the packages are published to.
pub const UPDATES_THROUGH_PACKAGE_MANAGER: bool = cfg!(target_os = "linux");

#[derive(Debug, Clone)]
pub struct AppUpdate {
    pub latest_version: String,
    pub release_url: String,
    /// The package for this platform, when the release has one with a digest to verify it.
    pub download: Option<UpdateDownload>,
}

#[derive(Debug, Clone)]
pub struct UpdateDownload {
    pub url: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct BackendUpdate {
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
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

/// The archive of the macOS app. Linux releases are distribution packages, which the package
/// manager installs.
fn asset_name(version: &str) -> Option<String> {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("macos", "x86_64") => "macos-x64",
        _ => return None,
    };
    Some(format!("versi-{version}-{platform}.zip"))
}

async fn latest_release(client: &reqwest::Client, repo: &str) -> Result<GitHubRelease, FetchError> {
    get_json(
        client,
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
    )
    .await
}

/// Check GitHub releases for a newer Versi version.
///
/// # Errors
/// Returns an error when the latest release cannot be fetched or parsed.
pub async fn check_for_update(
    client: &reqwest::Client,
    current_version: &str,
) -> Result<Option<AppUpdate>, FetchError> {
    let release = latest_release(client, GITHUB_REPO).await?;
    let latest = without_v(&release.tag_name);
    if !is_newer_version(latest, current_version) {
        return Ok(None);
    }

    let download = asset_name(latest)
        .and_then(|expected| release.assets.iter().find(|asset| asset.name == expected))
        .and_then(|asset| {
            Some(UpdateDownload {
                url: asset.browser_download_url.clone(),
                size: asset.size,
                sha256: parse_sha256_digest(asset.digest.as_deref()?)?,
            })
        });

    Ok(Some(AppUpdate {
        latest_version: latest.to_string(),
        release_url: release.html_url,
        download,
    }))
}

/// Check the latest GitHub release of a backend's repository (`owner/name`) for a version newer
/// than `current_version`.
///
/// # Errors
/// Returns an error when the latest release cannot be fetched or parsed.
pub async fn check_github_backend_update(
    client: &reqwest::Client,
    repo: &str,
    current_version: &str,
) -> Result<Option<BackendUpdate>, FetchError> {
    let release = latest_release(client, repo).await?;
    let latest = without_v(&release.tag_name);

    Ok(
        is_newer_version(latest, current_version).then(|| BackendUpdate {
            latest_version: latest.to_string(),
            release_url: release.html_url,
        }),
    )
}

fn without_v(version: &str) -> &str {
    version.strip_prefix('v').unwrap_or(version)
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Parses a semver version, also accepting a `v` prefix and a missing minor or patch component
/// (`1`, `1.2-beta`).
fn parse_semver(version: &str) -> Option<Version> {
    let version = without_v(version);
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

    #[test]
    fn version_comparison() {
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(is_newer_version("1.1.0", "1.0.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(is_newer_version("1.2", "1.1.9"));
        assert!(is_newer_version("1", "0.99.0"));
        assert!(is_newer_version("1.0.0", "1.0.0-beta.2"));
        assert!(is_newer_version("v3.0.0", "v2.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("v1.5.0", "1.5.0"));
        assert!(!is_newer_version("1.2", "1.2.0"));
        assert!(!is_newer_version("1.0.0-beta.2", "1.0.0-beta.10"));
        assert!(!is_newer_version("1.0.0", "1.0.1"));
        assert!(!is_newer_version("0.9.0", "1.0.0"));
        assert!(!is_newer_version("nightly", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "nightly"));
        assert!(!is_newer_version("rc-test", "abc"));
        assert!(!is_newer_version("1.2.3.4", "1.0.0"));
        assert!(is_newer_version("2-rc.1", "1.9.0"));
        assert!(!is_newer_version("2-rc.1", "2.0.0"));
    }

    #[test]
    fn parse_sha256_digest_accepts_only_full_sha256_hex_and_lowercases_it() {
        let parsed = parse_sha256_digest(
            "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        );
        assert_eq!(
            parsed.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );

        assert!(parse_sha256_digest("sha1:abc").is_none());
        assert!(parse_sha256_digest("sha256:not-hex").is_none());
        assert!(parse_sha256_digest("sha256:abcd").is_none());
        assert!(parse_sha256_digest("sha256").is_none());
    }
}
