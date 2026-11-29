use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl NodeVersion {
    #[must_use]
    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

impl fmt::Display for NodeVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Expected X.Y.Z format, got: {input}")]
pub struct VersionParseError {
    input: String,
}

impl FromStr for NodeVersion {
    type Err = VersionParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.').map(str::parse);

        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) => {
                Ok(Self::new(major, minor, patch))
            }
            _ => Err(VersionParseError {
                input: s.to_string(),
            }),
        }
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
    pub is_latest: bool,
}

#[derive(Debug, Clone)]
pub struct VersionGroup {
    pub major: u32,
    pub versions: Vec<InstalledVersion>,
    pub is_expanded: bool,
}

impl VersionGroup {
    /// Group versions by major, newest major and newest version first.
    #[must_use]
    pub fn from_versions(versions: &[InstalledVersion]) -> Vec<Self> {
        let mut sorted: Vec<&InstalledVersion> = versions.iter().collect();
        sorted.sort_by_key(|v| std::cmp::Reverse(v.version));

        sorted
            .chunk_by(|a, b| a.version.major == b.version.major)
            .map(|group| VersionGroup {
                major: group[0].version.major,
                versions: group.iter().copied().cloned().collect(),
                is_expanded: true,
            })
            .collect()
    }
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
    fn rejects_malformed_versions() {
        for input in [
            "",
            "v20",
            "v20.11",
            "v20.11.0.1",
            "vXX.11.0",
            "v20.11.x",
            "lts/iron",
        ] {
            assert!(input.parse::<NodeVersion>().is_err(), "{input:?}");
        }
    }

    #[test]
    fn orders_by_major_then_minor_then_patch() {
        let mut versions = [
            NodeVersion::new(20, 11, 1),
            NodeVersion::new(18, 20, 9),
            NodeVersion::new(20, 2, 30),
            NodeVersion::new(20, 11, 0),
        ];
        versions.sort();
        assert_eq!(
            versions.map(|v| v.to_string()),
            ["v18.20.9", "v20.2.30", "v20.11.0", "v20.11.1"]
        );
    }

    #[test]
    fn groups_by_major_newest_first() {
        let versions = ["v20.10.0", "v18.19.0", "v20.11.0"].map(|version| InstalledVersion {
            version: version.parse().unwrap(),
            is_default: false,
        });

        let groups = VersionGroup::from_versions(&versions);
        let summary: Vec<_> = groups
            .iter()
            .map(|g| {
                let versions: Vec<_> = g.versions.iter().map(|v| v.version.to_string()).collect();
                (g.major, g.is_expanded, versions)
            })
            .collect();

        assert_eq!(
            summary,
            [
                (
                    20,
                    true,
                    vec!["v20.11.0".to_string(), "v20.10.0".to_string()]
                ),
                (18, true, vec!["v18.19.0".to_string()]),
            ]
        );
    }
}
