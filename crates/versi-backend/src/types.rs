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
}
