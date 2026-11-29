use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{
    BackendDetection, BackendError, BackendProvider, BackendUpdate, VersionManager,
};

use crate::backend::FnmBackend;
use crate::detection::{detect_fnm, detect_fnm_dir};

pub struct FnmProvider;

#[async_trait]
impl BackendProvider for FnmProvider {
    fn name(&self) -> &'static str {
        "fnm"
    }

    fn display_name(&self) -> &'static str {
        "fnm (Fast Node Manager)"
    }

    fn shell_config_marker(&self) -> &'static str {
        "fnm env"
    }

    async fn detect(&self) -> BackendDetection {
        detect_fnm().await
    }

    async fn install_backend(&self) -> Result<(), BackendError> {
        versi_backend::run_github_install_script("Schniz", "fnm", ".ci/install.sh", "fnm-install")
            .await
    }

    async fn check_for_update(
        &self,
        client: &reqwest::Client,
        current_version: &str,
        _detection: &BackendDetection,
    ) -> Result<Option<BackendUpdate>, BackendError> {
        versi_core::check_github_backend_update(client, "Schniz/fnm", current_version)
            .await
            .map_err(|error| BackendError::NetworkError {
                operation: "fnm update check",
                details: error.to_string(),
            })
    }

    fn create_manager(&self, detection: &BackendDetection) -> Arc<dyn VersionManager> {
        let path = detection
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from("fnm"));
        let data_dir = detection.data_dir.clone().or_else(detect_fnm_dir);
        Arc::new(FnmBackend::new(path, data_dir))
    }
}
