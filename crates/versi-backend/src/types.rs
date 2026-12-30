use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// The `X.Y.Z` of `v27.0.0-alpha.X.Y.Z`. From Node.js 27 on, a release line is published as
    /// alpha releases for half a year before its first release. They are the only pre-releases
    /// in the release index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<[u32; 3]>,
}

impl NodeVersion {
    #[must_use]
    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            alpha: None,
        }
    }

    #[must_use]
    pub fn is_alpha(&self) -> bool {
        self.alpha.is_some()
    }
}

/// An alpha comes before the release it leads up to.
impl Ord for NodeVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let key = |version: &Self| {
            (
                version.major,
                version.minor,
                version.patch,
                version.alpha.is_none(),
                version.alpha,
            )
        };
        key(self).cmp(&key(other))
    }
}

impl PartialOrd for NodeVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for NodeVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some([major, minor, patch]) = self.alpha {
            write!(f, "-alpha.{major}.{minor}.{patch}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Expected X.Y.Z or X.Y.Z-alpha.X.Y.Z format, got: {input}")]
pub struct VersionParseError {
    input: String,
}

impl FromStr for NodeVersion {
    type Err = VersionParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        fn triple(text: &str) -> Option<[u32; 3]> {
            let mut parts = text.split('.').map(str::parse);
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) => {
                    Some([major, minor, patch])
                }
                _ => None,
            }
        }

        let s = s.trim();
        let version = s.strip_prefix('v').unwrap_or(s);
        let (release, alpha) = match version.split_once("-alpha.") {
            Some((release, alpha)) => (release, Some(alpha)),
            None => (version, None),
        };

        let parsed = || {
            let [major, minor, patch] = triple(release)?;
            let alpha = match alpha {
                Some(alpha) => Some(triple(alpha)?),
                None => None,
            };
            Some(Self {
                major,
                minor,
                patch,
                alpha,
            })
        };
        parsed().ok_or_else(|| VersionParseError {
            input: s.to_string(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct InstalledVersion {
    pub version: NodeVersion,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteVersion {
    pub version: NodeVersion,
    pub lts_codename: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_and_without_prefix_and_whitespace() {
        let expected = NodeVersion::new(20, 11, 0);
        for input in ["v20.11.0", "20.11.0", "  v20.11.0\n"] {
            assert_eq!(input.parse::<NodeVersion>().unwrap(), expected, "{input:?}");
        }
        assert_eq!(expected.to_string(), "v20.11.0");
    }

    #[test]
    fn alpha_releases_keep_their_number_and_come_before_the_release() {
        let parse = |text: &str| text.parse::<NodeVersion>().unwrap();
        let alpha = parse("v27.0.0-alpha.0.6.0");

        assert_eq!(alpha.to_string(), "v27.0.0-alpha.0.6.0");
        assert!(alpha.is_alpha());
        assert!(parse("v26.15.1") < parse("v27.0.0-alpha.0.0.0"));
        assert!(parse("v27.0.0-alpha.0.5.1") < alpha);
        assert!(alpha < parse("v27.0.0-alpha.0.10.0"));
        assert!(parse("v27.0.0-alpha.0.10.0") < parse("v27.0.0"));
    }

    #[test]
    fn rejects_malformed_versions() {
        for input in [
            "",
            "v20",
            "v20.11",
            "v20.11.0.1",
            "vXX.11.0",
            "v20.11.x",
            "lts/iron",
            "v27.0.0-alpha.1",
            "v27.0.0-rc.1",
            "v27.0.0-alpha.0.6.0-x",
        ] {
            assert!(input.parse::<NodeVersion>().is_err(), "{input:?}");
        }
    }
}
