use std::collections::HashMap;

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::http::error_body_snippet;

const SECURITY_INDEX_URL: &str =
    "https://raw.githubusercontent.com/nodejs/security-wg/main/vuln/core/index.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAdvisory {
    #[serde(default)]
    pub cve: Vec<String>,
    #[serde(default)]
    pub vulnerable: String,
    #[serde(default)]
    pub patched: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default, rename = "ref")]
    pub reference: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub overview: String,
    #[serde(default, rename = "affectedEnvironments")]
    pub affected_environments: Vec<String>,
}

#[derive(Debug, Error)]
pub enum SecurityAdvisoryError {
    #[error("failed to fetch security advisory index: {0}")]
    Request(#[source] reqwest::Error),
    #[error("failed to fetch security advisory index: HTTP {status}{body_snippet}")]
    HttpStatus {
        status: reqwest::StatusCode,
        body_snippet: String,
    },
    #[error("failed to parse security advisory index: {0}")]
    Parse(#[source] reqwest::Error),
}

/// Fetch Node.js core security advisories.
///
/// # Errors
/// Returns an error when the advisory index cannot be downloaded or parsed.
pub async fn fetch_security_advisories(
    client: &reqwest::Client,
) -> Result<HashMap<String, SecurityAdvisory>, SecurityAdvisoryError> {
    let response = client
        .get(SECURITY_INDEX_URL)
        .header("User-Agent", crate::http::USER_AGENT)
        .send()
        .await
        .map_err(SecurityAdvisoryError::Request)?;

    let status = response.status();
    if !status.is_success() {
        return Err(SecurityAdvisoryError::HttpStatus {
            status,
            body_snippet: error_body_snippet(response).await,
        });
    }

    response.json().await.map_err(SecurityAdvisoryError::Parse)
}

fn parse_requirement_expression(requirement: &str) -> Vec<VersionReq> {
    requirement
        .split("||")
        .map(str::trim)
        .filter(|clause| !clause.is_empty())
        .filter_map(|clause| VersionReq::parse(clause).ok())
        .collect()
}

/// The matching half of a [`SecurityAdvisory`], with its version ranges parsed
/// once so it can be checked against many versions.
#[derive(Debug)]
pub struct CachedPreparedAdvisory {
    vulnerable: Vec<VersionReq>,
    patched: Vec<VersionReq>,
    affected_environments: Vec<String>,
}

impl CachedPreparedAdvisory {
    #[must_use]
    pub fn from_advisory(advisory: &SecurityAdvisory) -> Self {
        Self {
            vulnerable: parse_requirement_expression(&advisory.vulnerable),
            patched: parse_requirement_expression(&advisory.patched),
            affected_environments: advisory.affected_environments.clone(),
        }
    }

    #[must_use]
    pub fn affects_version_on_platform(&self, version: &str, platform: &str) -> bool {
        let environments = &self.affected_environments;
        if !environments.is_empty()
            && !environments.iter().any(|entry| {
                entry.eq_ignore_ascii_case("all") || entry.eq_ignore_ascii_case(platform)
            })
        {
            return false;
        }

        let version = version.trim();
        let Ok(version) = Version::parse(version.strip_prefix('v').unwrap_or(version)) else {
            return false;
        };

        self.vulnerable.iter().any(|req| req.matches(&version))
            && !self.patched.iter().any(|req| req.matches(&version))
    }
}

#[cfg(test)]
mod tests {
    use super::{CachedPreparedAdvisory, SecurityAdvisory};

    fn advisory(
        vulnerable: &str,
        patched: &str,
        affected_environments: &[&str],
    ) -> CachedPreparedAdvisory {
        CachedPreparedAdvisory::from_advisory(&SecurityAdvisory {
            cve: vec!["CVE-2026-0001".to_string()],
            vulnerable: vulnerable.to_string(),
            patched: patched.to_string(),
            severity: "high".to_string(),
            reference: "https://nodejs.org/en/blog/vulnerability/example".to_string(),
            description: "example".to_string(),
            overview: "example overview".to_string(),
            affected_environments: affected_environments
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
        })
    }

    #[test]
    fn affects_version_on_platform_supports_or_clauses() {
        let advisory = advisory("20.x || 22.x", "^20.20.0 || ^22.22.0", &["all"]);

        assert!(advisory.affects_version_on_platform("v20.19.4", "darwin"));
        assert!(advisory.affects_version_on_platform("22.21.1", "linux"));
        assert!(!advisory.affects_version_on_platform("24.1.0", "linux"));
        assert!(!advisory.affects_version_on_platform("v20.20.0", "linux"));
        assert!(!advisory.affects_version_on_platform("v22.22.0", "linux"));
    }

    #[test]
    fn affects_version_on_platform_handles_wildcards_and_comparators() {
        let advisory = advisory("<= 10 || <6.2.0", ">= 10.9.0 || ^6.2.1", &["all"]);

        assert!(advisory.affects_version_on_platform("v10.8.0", "linux"));
        assert!(advisory.affects_version_on_platform("v6.1.0", "linux"));
        assert!(!advisory.affects_version_on_platform("v10.9.0", "linux"));
        assert!(!advisory.affects_version_on_platform("v6.2.1", "linux"));
    }

    #[test]
    fn affects_version_on_platform_filters_platforms() {
        let advisory = advisory("22.x", "^22.22.0", &["Linux", "win32"]);

        assert!(advisory.affects_version_on_platform("v22.21.1", "linux"));
        assert!(advisory.affects_version_on_platform("v22.21.1", "LINUX"));
        assert!(advisory.affects_version_on_platform("v22.21.1", "win32"));
        assert!(!advisory.affects_version_on_platform("v22.21.1", "darwin"));
    }

    #[test]
    fn affects_version_on_platform_returns_false_for_unparseable_versions() {
        let advisory = advisory("22.x", "^22.22.0", &["all"]);

        assert!(!advisory.affects_version_on_platform("lts/*", "linux"));
    }

    #[test]
    fn empty_affected_environments_matches_all_platforms() {
        let adv = advisory("22.x", "^22.22.0", &[]);

        assert!(adv.affects_version_on_platform("v22.21.0", "darwin"));
        assert!(adv.affects_version_on_platform("v22.21.0", "win32"));
    }
}
