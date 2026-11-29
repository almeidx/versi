use std::path::PathBuf;

use versi_backend::{BackendDetection, BackendError};

use crate::backend::NvmBackend;

/// Detect nvm-sh (reported with `data_dir` set to its `NVM_DIR`) or
/// nvm-windows (reported with only `path` set to its executable).
pub(crate) async fn detect_nvm() -> BackendDetection {
    let backend = if let Some(nvm_dir) = find_unix_nvm_dir() {
        NvmBackend::Unix { nvm_dir }
    } else if let Some(nvm_exe) = find_windows_nvm_exe() {
        NvmBackend::Windows { nvm_exe }
    } else {
        return BackendDetection::default();
    };

    let version = backend
        .version()
        .await
        .inspect_err(|error| log::debug!("Failed to get nvm version from {backend:?}: {error}"))
        .ok();
    let (path, data_dir) = match backend {
        NvmBackend::Unix { nvm_dir } => (nvm_dir.clone(), Some(nvm_dir)),
        NvmBackend::Windows { nvm_exe } => (nvm_exe, None),
    };

    BackendDetection {
        path: Some(path),
        version,
        data_dir,
    }
}

fn find_unix_nvm_dir() -> Option<PathBuf> {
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

fn find_windows_nvm_exe() -> Option<PathBuf> {
    which::which("nvm").ok().or_else(|| {
        ["APPDATA", "ProgramFiles"]
            .into_iter()
            .filter_map(|var| std::env::var(var).ok())
            .map(|dir| PathBuf::from(dir).join("nvm").join("nvm.exe"))
            .find(|path| path.exists())
    })
}

#[cfg(unix)]
pub(crate) async fn install_nvm() -> Result<(), BackendError> {
    versi_backend::run_github_install_script("nvm-sh", "nvm", "install.sh", "nvm-install").await
}

#[cfg(windows)]
pub(crate) async fn install_nvm() -> Result<(), BackendError> {
    use versi_core::InstallerAttempt;

    const ATTEMPTS: [InstallerAttempt; 3] = [
        InstallerAttempt {
            label: "winget",
            program: "winget",
            args: &[
                "install",
                "--id",
                "CoreyButler.NVMforWindows",
                "--source",
                "winget",
                "--silent",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ],
        },
        InstallerAttempt {
            label: "choco",
            program: "choco",
            args: &["install", "nvm", "-y"],
        },
        InstallerAttempt {
            label: "scoop",
            program: "scoop",
            args: &["install", "nvm"],
        },
    ];

    let mut failures = Vec::new();
    for attempt in &ATTEMPTS {
        match versi_core::run_installer_attempt(attempt).await {
            Ok(()) => return Ok(()),
            Err(error) => failures.push(error.to_string()),
        }
    }

    Err(BackendError::install_failed(
        "run installer command",
        format!(
            "all nvm-windows install attempts failed: {}",
            failures.join("; ")
        ),
    ))
}
