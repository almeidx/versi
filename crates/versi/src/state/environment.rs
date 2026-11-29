use std::collections::HashSet;

use versi_backend::{InstalledVersion, NodeVersion};

use super::FetchState;

#[derive(Debug, Default)]
pub struct EnvironmentState {
    /// Newest first.
    pub installed_versions: Vec<InstalledVersion>,
    pub installed_set: HashSet<NodeVersion>,
    pub default_version: Option<NodeVersion>,
    /// Majors whose versions the list hides.
    pub collapsed: HashSet<u32>,
    pub load: FetchState,
}

impl EnvironmentState {
    /// Replaces the installed versions. A major that is gone is expanded if it comes back.
    pub fn update_versions(&mut self, mut versions: Vec<InstalledVersion>) {
        versions.sort_by_key(|installed| std::cmp::Reverse(installed.version));
        self.default_version = versions.iter().find(|v| v.is_default).map(|v| v.version);
        self.installed_set = versions.iter().map(|v| v.version).collect();
        self.collapsed
            .retain(|major| versions.iter().any(|v| v.version.major == *major));
        self.installed_versions = versions;
    }

    /// The installed versions of each major, newest major first.
    pub fn groups(&self) -> impl Iterator<Item = &[InstalledVersion]> {
        self.installed_versions
            .chunk_by(|a, b| a.version.major == b.version.major)
    }

    pub fn is_expanded(&self, major: u32) -> bool {
        !self.collapsed.contains(&major)
    }
}

#[cfg(test)]
mod tests {
    use versi_backend::NodeVersion;

    use super::EnvironmentState;
    use crate::test_fixtures::installed;

    #[test]
    fn update_versions_groups_by_major_newest_first_and_finds_the_default() {
        let mut state = EnvironmentState::default();

        state.update_versions(vec![
            installed("v20.10.0", false),
            installed("v18.19.1", false),
            installed("v20.11.0", true),
        ]);

        assert_eq!(state.default_version, Some(NodeVersion::new(20, 11, 0)));
        assert!(state.installed_set.contains(&NodeVersion::new(18, 19, 1)));
        let groups: Vec<Vec<String>> = state
            .groups()
            .map(|group| group.iter().map(|v| v.version.to_string()).collect())
            .collect();
        assert_eq!(groups, [vec!["v20.11.0", "v20.10.0"], vec!["v18.19.1"]]);
    }
}
