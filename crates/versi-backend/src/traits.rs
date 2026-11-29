use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::mpsc;

use versi_core::BackendUpdate;

use crate::error::BackendError;
use crate::types::{InstalledVersion, RemoteVersion};

/// Where a backend was found; `path` is `None` when it is not installed.
#[derive(Debug, Clone, Default)]
pub struct BackendDetection {
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub data_dir: Option<PathBuf>,
}

#[async_trait]
pub trait BackendProvider: Send + Sync {
    fn name(&self) -> &'static str;
    /// Shown in the UI and written as the comment above the shell init line.
    fn display_name(&self) -> &'static str;
    fn shell_config_marker(&self) -> &'static str;
    async fn detect(&self) -> BackendDetection;
    async fn install_backend(&self) -> Result<(), BackendError>;
    async fn check_for_update(
        &self,
        client: &reqwest::Client,
        current_version: &str,
        detection: &BackendDetection,
    ) -> Result<Option<BackendUpdate>, BackendError>;
    fn create_manager(&self, detection: &BackendDetection) -> Arc<dyn VersionManager>;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about a backend, not a state"
)]
pub struct ManagerCapabilities {
    pub supports_auto_switch: bool,
    pub supports_corepack: bool,
    pub supports_resolve_engines: bool,
    /// The backend holds one Node.js version: installing another replaces it.
    pub single_version: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ShellInitOptions {
    pub use_on_cd: bool,
    pub resolve_engines: bool,
    pub corepack_enabled: bool,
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
pub trait VersionManager: Send + Sync {
    fn name(&self) -> &'static str;

    fn capabilities(&self) -> ManagerCapabilities;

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

    fn shell_init_command(&self, shell: &str, options: &ShellInitOptions) -> Option<String>;
}
