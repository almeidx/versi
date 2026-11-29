use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{
    BackendDetection, BackendError, BackendProvider, BackendUpdate, VersionManager,
};

use crate::backend::NvmBackend;
use crate::detection::detect_nvm;

pub struct NvmProvider;

/// Inverse of [`detect_nvm`]; an empty detection assumes the default nvm
/// location. That path ends up quoted in shell startup files, where `~` would
/// not expand, so it is spelled out.
fn backend_from_detection(detection: &BackendDetection) -> NvmBackend {
    NvmBackend {
        nvm_dir: detection
            .data_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".nvm")),
    }
}

#[async_trait]
impl BackendProvider for NvmProvider {
    fn name(&self) -> &'static str {
        "nvm"
    }

    fn display_name(&self) -> &'static str {
        "nvm (Node Version Manager)"
    }

    fn shell_config_marker(&self) -> &'static str {
        "NVM_DIR"
    }

    async fn detect(&self) -> BackendDetection {
        detect_nvm().await
    }

    async fn install_backend(&self) -> Result<(), BackendError> {
        versi_backend::run_github_install_script("nvm-sh", "nvm", "install.sh", "nvm-install").await
    }

    async fn check_for_update(
        &self,
        client: &reqwest::Client,
        current_version: &str,
        _detection: &BackendDetection,
    ) -> Result<Option<BackendUpdate>, BackendError> {
        versi_core::check_github_backend_update(client, "nvm-sh/nvm", current_version)
            .await
            .map_err(|error| BackendError::NetworkError {
                operation: "nvm update check",
                details: error.to_string(),
            })
    }

    fn create_manager(&self, detection: &BackendDetection) -> Arc<dyn VersionManager> {
        Arc::new(backend_from_detection(detection))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use versi_backend::BackendDetection;

    use super::backend_from_detection;

    #[test]
    fn backend_uses_detected_dir_or_the_default_location() {
        let detected = BackendDetection {
            path: Some(PathBuf::from("/opt/nvm")),
            version: None,
            data_dir: Some(PathBuf::from("/opt/nvm")),
        };
        assert_eq!(
            backend_from_detection(&detected).nvm_dir,
            Path::new("/opt/nvm")
        );

        let default_dir = backend_from_detection(&BackendDetection::default()).nvm_dir;
        assert!(default_dir.is_absolute() && default_dir.ends_with(".nvm"));
    }
}
