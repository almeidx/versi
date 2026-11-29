use std::path::PathBuf;

use versi_backend::BackendDetection;

use crate::backend::NvmBackend;

/// Detect nvm, reporting its `NVM_DIR` as both `path` and `data_dir`.
pub(crate) async fn detect_nvm() -> BackendDetection {
    let Some(nvm_dir) = find_nvm_dir() else {
        return BackendDetection::default();
    };
    let backend = NvmBackend { nvm_dir };

    let version = backend
        .version()
        .await
        .inspect_err(|error| log::debug!("Failed to get nvm version from {backend:?}: {error}"))
        .ok();

    BackendDetection {
        path: Some(backend.nvm_dir.clone()),
        version,
        data_dir: Some(backend.nvm_dir),
    }
}

fn find_nvm_dir() -> Option<PathBuf> {
    [
        std::env::var("NVM_DIR").ok().map(PathBuf::from),
        dirs::home_dir().map(|home| home.join(".nvm")),
        std::env::var("XDG_CONFIG_HOME")
            .ok()
            .map(|xdg| PathBuf::from(xdg).join("nvm")),
    ]
    .into_iter()
    .flatten()
    .find(|dir| dir.join("nvm.sh").exists())
}
