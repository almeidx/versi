use std::collections::HashSet;

use tokio_util::sync::CancellationToken;
use versi_backend::{InstalledVersion, NodeVersion, VersionGroup};

use crate::error::AppError;

#[derive(Debug)]
pub struct EnvironmentState {
    pub installed_versions: Vec<InstalledVersion>,
    pub installed_set: HashSet<NodeVersion>,
    pub version_groups: Vec<VersionGroup>,
    pub default_version: Option<NodeVersion>,
    pub loading: bool,
    pub error: Option<AppError>,
    pub load_request_seq: u64,
    pub load_cancel_token: Option<CancellationToken>,
}

impl EnvironmentState {
    pub fn new() -> Self {
        Self {
            installed_versions: Vec::new(),
            installed_set: HashSet::new(),
            version_groups: Vec::new(),
            default_version: None,
            loading: true,
            error: None,
            load_request_seq: 0,
            load_cancel_token: None,
        }
    }

    pub fn prepare_load(&mut self) -> (u64, CancellationToken) {
        if let Some(token) = self.load_cancel_token.take() {
            token.cancel();
        }
        self.loading = true;
        self.error = None;
        self.load_request_seq = self.load_request_seq.wrapping_add(1);
        let cancel_token = CancellationToken::new();
        self.load_cancel_token = Some(cancel_token.clone());
        (self.load_request_seq, cancel_token)
    }

    /// Replaces the installed versions, keeping which groups the user collapsed.
    pub fn update_versions(&mut self, versions: Vec<InstalledVersion>) {
        self.default_version = versions.iter().find(|v| v.is_default).map(|v| v.version);
        self.installed_set = versions.iter().map(|v| v.version).collect();
        let mut groups = VersionGroup::from_versions(&versions);
        for group in &mut groups {
            if let Some(previous) = self
                .version_groups
                .iter()
                .find(|previous| previous.major == group.major)
            {
                group.is_expanded = previous.is_expanded;
            }
        }
        self.version_groups = groups;
        self.installed_versions = versions;
        self.loading = false;
        self.error = None;
    }
}

#[cfg(test)]
mod tests {
    use versi_backend::NodeVersion;

    use super::EnvironmentState;
    use crate::test_fixtures::installed;

    #[test]
    fn update_versions_refreshes_collections_and_default() {
        let mut state = EnvironmentState::new();
        state.error = Some(crate::error::AppError::environment_load_failed("old error"));

        state.update_versions(vec![
            installed("v20.11.0", true),
            installed("v18.19.1", false),
        ]);

        assert_eq!(state.default_version, Some(NodeVersion::new(20, 11, 0)));
        assert!(state.installed_set.contains(&NodeVersion::new(18, 19, 1)));
        assert_eq!(state.version_groups.len(), 2);
        assert!(!state.loading);
        assert!(state.error.is_none());
    }

    #[test]
    fn update_versions_keeps_collapsed_groups_collapsed() {
        let mut state = EnvironmentState::new();
        state.update_versions(vec![
            installed("v20.11.0", true),
            installed("v18.19.1", false),
        ]);
        state.version_groups[1].is_expanded = false;

        state.update_versions(vec![
            installed("v22.1.0", false),
            installed("v20.11.0", true),
            installed("v18.19.1", false),
        ]);

        let expanded: Vec<(u32, bool)> = state
            .version_groups
            .iter()
            .map(|group| (group.major, group.is_expanded))
            .collect();
        assert_eq!(expanded, vec![(22, true), (20, true), (18, false)]);
    }
}
