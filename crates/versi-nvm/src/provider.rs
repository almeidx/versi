use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{BackendError, BackendProvider, DetectedBackend, VersionManager};

use crate::backend::{NvmBackend, NvmDirs};

pub struct NvmProvider;

#[async_trait]
impl BackendProvider for NvmProvider {
    fn name(&self) -> &'static str {
        "nvm"
    }

    fn display_name(&self) -> &'static str {
        "nvm (Node Version Manager)"
    }

    fn release_repo(&self) -> &'static str {
        "nvm-sh/nvm"
    }

    async fn detect(&self) -> Option<DetectedBackend> {
        let backend = NvmBackend::detect()?;
        let version = backend
            .version()
            .await
            .inspect_err(|error| log::debug!("Failed to get nvm version from {backend:?}: {error}"))
            .ok();
        Some(DetectedBackend {
            version,
            manager: Arc::new(backend),
        })
    }

    /// The path ends up quoted in shell startup files, where `~` would not expand, so it is
    /// spelled out.
    fn default_manager(&self) -> Arc<dyn VersionManager> {
        Arc::new(NvmBackend {
            nvm_dir: NvmDirs::from_env().install_dir().unwrap_or_default(),
        })
    }

    async fn install_backend(&self, client: &reqwest::Client) -> Result<(), BackendError> {
        versi_backend::run_github_install_script(client, self.release_repo(), "install.sh").await
    }
}
