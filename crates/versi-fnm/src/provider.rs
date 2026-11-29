use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{BackendError, BackendProvider, DetectedBackend, VersionManager, cli_version};

use crate::backend::FnmBackend;

pub struct FnmProvider;

#[async_trait]
impl BackendProvider for FnmProvider {
    fn name(&self) -> &'static str {
        "fnm"
    }

    fn display_name(&self) -> &'static str {
        "fnm (Fast Node Manager)"
    }

    fn release_repo(&self) -> &'static str {
        "Schniz/fnm"
    }

    async fn detect(&self) -> Option<DetectedBackend> {
        let backend = FnmBackend::detect()?;
        Some(DetectedBackend {
            version: cli_version(&backend.path).await,
            manager: Arc::new(backend),
        })
    }

    fn default_manager(&self) -> Arc<dyn VersionManager> {
        Arc::new(FnmBackend {
            path: PathBuf::from("fnm"),
            data_dir: None,
        })
    }

    async fn install_backend(&self, client: &reqwest::Client) -> Result<(), BackendError> {
        versi_backend::run_github_install_script(client, self.release_repo(), ".ci/install.sh")
            .await
    }
}
