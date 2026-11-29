use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTarget {
    Version(versi_backend::NodeVersion),
    /// All installed versions of one major.
    Major(u32),
}

#[derive(Debug, Clone, Copy)]
pub struct ContextMenu {
    pub target: MenuTarget,
    pub position: iced::Point,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub id: usize,
    pub message: String,
    pub created_at: Instant,
}

impl Toast {
    pub fn error(id: usize, message: String) -> Self {
        Self {
            id,
            message,
            created_at: Instant::now(),
        }
    }

    pub fn is_expired(&self, timeout_secs: u64) -> bool {
        self.created_at.elapsed().as_secs() >= timeout_secs
    }
}

#[derive(Debug, Clone)]
pub struct SettingsModalState {
    pub shell_statuses: Vec<ShellSetupStatus>,
    pub checking_shells: bool,
    pub log_file_size: Option<u64>,
    pub log_file_path: String,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        let log_file_path = versi_core::AppPaths::new()
            .map_or_default(|paths| paths.log_file().to_string_lossy().to_string());
        Self {
            shell_statuses: Vec::new(),
            checking_shells: false,
            log_file_size: None,
            log_file_path,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ShellSetupStatus {
    pub shell_type: versi_shell::ShellType,
    pub shell_name: String,
    pub status: ShellVerificationStatus,
    pub configuring: bool,
}

#[derive(Debug, Clone)]
pub enum ShellVerificationStatus {
    Configured,
    NotConfigured,
    /// The active backend cannot be set up in this shell.
    Unsupported,
    NoConfigFile,
    FunctionalButNotInConfig,
    Error,
}
