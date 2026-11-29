use std::fmt::Debug;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::error::BackendError;
use crate::shell::{ShellFlag, ShellType};
use crate::types::{InstalledVersion, RemoteVersion};

#[derive(Debug, Clone)]
pub struct DetectedBackend {
    /// The version of the backend tool itself, when it could be read.
    pub version: Option<String>,
    pub manager: Arc<dyn VersionManager>,
}

#[async_trait]
pub trait BackendProvider: Send + Sync {
    /// The backend's command, which is also how settings refer to it.
    fn name(&self) -> &'static str;
    /// Shown in the UI and written as the comment above the shell init line.
    fn display_name(&self) -> &'static str;
    /// The GitHub repository (`owner/name`) that publishes the backend's releases.
    fn release_repo(&self) -> &'static str;
    async fn detect(&self) -> Option<DetectedBackend>;
    /// The backend where `install_backend` puts it, for setting up a shell before it has been
    /// detected.
    fn default_manager(&self) -> Arc<dyn VersionManager>;
    async fn install_backend(&self, client: &reqwest::Client) -> Result<(), BackendError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallProgress {
    Downloading {
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    Extracting,
    Configuring,
}

#[async_trait]
pub trait VersionManager: Send + Sync + Debug {
    /// Whether the backend holds one Node.js version, so that installing another replaces it.
    fn single_version(&self) -> bool {
        false
    }

    async fn list_installed(&self) -> Result<Vec<InstalledVersion>, BackendError>;

    async fn list_remote(&self) -> Result<Vec<RemoteVersion>, BackendError>;

    /// Install `version`, reporting progress on `progress_tx` when the
    /// backend can observe it.
    async fn install(
        &self,
        version: &str,
        progress_tx: mpsc::Sender<InstallProgress>,
    ) -> Result<(), BackendError>;

    async fn uninstall(&self, version: &str) -> Result<(), BackendError>;

    async fn set_default(&self, version: &str) -> Result<(), BackendError>;

    /// Text that identifies the backend's init line in a shell config file; every
    /// `shell_init_command` contains it.
    fn shell_config_marker(&self) -> &'static str;

    /// The line that initializes the backend in `shell`, without any of its `shell_flags`;
    /// `None` when the backend cannot be used from that shell.
    fn shell_init_command(&self, shell: ShellType) -> Option<String>;

    /// The optional flags of the init line, each written right after the marker.
    fn shell_flags(&self) -> &'static [ShellFlag] {
        &[]
    }
}
