use std::collections::HashSet;
use std::f32::consts::TAU;

use versi_backend::{InstalledVersion, NodeVersion};

use super::FetchState;

#[derive(Debug, Default)]
pub struct EnvironmentState {
    /// Newest first.
    pub installed_versions: Vec<InstalledVersion>,
    pub installed_set: HashSet<NodeVersion>,
    pub default_version: Option<NodeVersion>,
    /// Versions that may be the default instead of `default_version`: making them the default was
    /// reported as failed, but it can have taken effect, as when it ran into the time limit.
    pub unconfirmed_defaults: Vec<NodeVersion>,
    /// Majors whose versions the list hides.
    pub collapsed: HashSet<u32>,
    pub load: FetchState,
}

impl EnvironmentState {
    /// Replaces the installed versions with those a reload found, which settles what the default
    /// is. A major that is gone is expanded if it comes back.
    pub fn update_versions(&mut self, mut versions: Vec<InstalledVersion>) {
        versions.sort_by_key(|installed| std::cmp::Reverse(installed.version));
        self.default_version = versions.iter().find(|v| v.is_default).map(|v| v.version);
        self.unconfirmed_defaults.clear();
        self.installed_set = versions.iter().map(|v| v.version).collect();
        self.collapsed
            .retain(|major| versions.iter().any(|v| v.version.major == *major));
        self.installed_versions = versions;
    }

    /// Records that `version` has become the default, ahead of the reload that will show it.
    pub fn set_default(&mut self, version: NodeVersion) {
        self.default_version = Some(version);
        self.unconfirmed_defaults.clear();
        for installed in &mut self.installed_versions {
            installed.is_default = installed.version == version;
        }
    }

    /// Records that making `version` the default failed. Start a reload right after: it supersedes
    /// one in flight, which may have looked too early, so the next to succeed settles the default.
    pub fn set_default_failed(&mut self, version: NodeVersion) {
        if self.default_version != Some(version) {
            self.unconfirmed_defaults.push(version);
        }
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

/// The refresh icon, which spins while a refresh loads the installed versions.
#[derive(Debug, Default)]
pub enum RefreshSpinner {
    #[default]
    Stopped,
    Spinning {
        /// In radians, less than a full turn.
        angle: f32,
    },
}

impl RefreshSpinner {
    /// How far the icon turns per animation frame.
    const STEP: f32 = TAU / 40.0;

    /// Sets the icon spinning. One that already is carries on from its angle, so it does not
    /// jump.
    pub fn start(&mut self) {
        if !self.is_spinning() {
            *self = Self::Spinning { angle: 0.0 };
        }
    }

    /// Turns the icon by one frame. Unless versions are still `loading`, it stops at the end
    /// of the turn.
    pub fn advance(&mut self, loading: bool) {
        // A frame can still arrive after the icon has stopped.
        let Self::Spinning { angle } = self else {
            return;
        };
        *angle += Self::STEP;
        if *angle >= TAU {
            if loading {
                *angle -= TAU;
            } else {
                *self = Self::Stopped;
            }
        }
    }

    pub fn is_spinning(&self) -> bool {
        matches!(self, Self::Spinning { .. })
    }

    pub fn angle(&self) -> f32 {
        match self {
            Self::Stopped => 0.0,
            Self::Spinning { angle } => *angle,
        }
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
