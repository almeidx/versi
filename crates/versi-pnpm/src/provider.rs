use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{
    BackendDetection, BackendError, BackendProvider, BackendUpdate, VersionManager,
};

use crate::backend::PnpmBackend;
use crate::detection::{detect_pnpm, pnpm_home};

pub struct PnpmProvider;

#[async_trait]
impl BackendProvider for PnpmProvider {
    fn name(&self) -> &'static str {
        "pnpm"
    }

    fn display_name(&self) -> &'static str {
        "pnpm"
    }

    fn shell_config_marker(&self) -> &'static str {
        "PNPM_HOME"
    }

    async fn detect(&self) -> BackendDetection {
        detect_pnpm().await
    }

    async fn install_backend(&self) -> Result<(), BackendError> {
        versi_backend::run_github_install_script(
            "pnpm",
            "get.pnpm.io",
            "install.sh",
            "pnpm-install",
        )
        .await
    }

    async fn check_for_update(
        &self,
        client: &reqwest::Client,
        current_version: &str,
        _detection: &BackendDetection,
    ) -> Result<Option<BackendUpdate>, BackendError> {
        versi_core::check_github_backend_update(client, "pnpm/pnpm", current_version)
            .await
            .map_err(|error| BackendError::NetworkError {
                operation: "pnpm update check",
                details: error.to_string(),
            })
    }

    /// An empty detection assumes pnpm on `PATH` and its default home.
    fn create_manager(&self, detection: &BackendDetection) -> Arc<dyn VersionManager> {
        Arc::new(PnpmBackend {
            path: detection
                .path
                .clone()
                .unwrap_or_else(|| PathBuf::from("pnpm")),
            home: detection
                .data_dir
                .clone()
                .or_else(pnpm_home)
                .unwrap_or_default(),
        })
    }
}
