use versi_backend::NodeVersion;

#[derive(Debug, Clone)]
pub enum Modal {
    /// Confirms "Update All"; what it does is derived from current state.
    UpdateAll {
        remove_old: bool,
    },
    /// Chooses what "Clean Up" removes; the list is derived from current state.
    CleanUp {
        older: bool,
        end_of_life: bool,
    },
    /// Confirms uninstalling exactly `versions`.
    ConfirmRemove {
        title: String,
        note: Option<&'static str>,
        versions: Vec<NodeVersion>,
    },
    VersionDetail(NodeVersion),
    KeyboardShortcuts,
}
