use std::sync::Arc;

use async_trait::async_trait;

use versi_backend::{
    BackendDetection, BackendError, BackendProvider, BackendUpdate, VersionManager,
};

use crate::backend::NvmBackend;
use crate::detection::{detect_nvm, install_nvm};

pub struct NvmProvider;

/// Inverse of [`detect_nvm`]: `data_dir` identifies nvm-sh, a lone `path`
/// identifies nvm-windows, and an empty detection assumes the default nvm-sh
/// location. That path ends up quoted in shell startup files, where `~` would
/// not expand, so it is spelled out.
fn backend_from_detection(detection: &BackendDetection) -> NvmBackend {
    match (&detection.data_dir, &detection.path) {
        (Some(nvm_dir), _) => NvmBackend::Unix {
            nvm_dir: nvm_dir.clone(),
        },
        (None, Some(nvm_exe)) => NvmBackend::Windows {
            nvm_exe: nvm_exe.clone(),
        },
        (None, None) => NvmBackend::Unix {
            nvm_dir: dirs::home_dir().unwrap_or_default().join(".nvm"),
        },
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
        install_nvm().await
    }

    async fn check_for_update(
        &self,
        client: &reqwest::Client,
        current_version: &str,
        detection: &BackendDetection,
    ) -> Result<Option<BackendUpdate>, BackendError> {
        let repo = match (&detection.data_dir, &detection.path) {
            (None, Some(_)) => "coreybutler/nvm-windows",
            _ => "nvm-sh/nvm",
        };

        versi_core::check_github_backend_update(client, repo, current_version)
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

    use super::{NvmBackend, backend_from_detection};

    fn detection(path: Option<&str>, data_dir: Option<&str>) -> BackendDetection {
        BackendDetection {
            path: path.map(PathBuf::from),
            version: None,
            data_dir: data_dir.map(PathBuf::from),
        }
    }

    #[test]
    fn backend_variant_follows_detection_shape() {
        let unix = detection(Some("/home/user/.nvm"), Some("/home/user/.nvm"));
        assert!(matches!(
            backend_from_detection(&unix),
            NvmBackend::Unix { nvm_dir } if nvm_dir == Path::new("/home/user/.nvm")
        ));

        let windows = detection(Some("C:\\nvm\\nvm.exe"), None);
        assert!(matches!(
            backend_from_detection(&windows),
            NvmBackend::Windows { nvm_exe } if nvm_exe == Path::new("C:\\nvm\\nvm.exe")
        ));

        assert!(matches!(
            backend_from_detection(&detection(None, None)),
            NvmBackend::Unix { nvm_dir } if nvm_dir.is_absolute() && nvm_dir.ends_with(".nvm")
        ));
    }
}
