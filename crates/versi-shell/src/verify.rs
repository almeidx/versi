use std::sync::Arc;

use tokio::process::Command;
use versi_backend::ShellType;

use crate::config::ShellConfig;
use crate::detect::existing_config_file;

#[derive(Debug, Clone)]
pub enum VerificationResult {
    /// The config has the init line, with these of the queried flags on it.
    Configured {
        flags: Vec<String>,
    },
    NotConfigured,
    ConfigFileNotFound,
    FunctionalButNotInConfig,
    /// The config file exists but could not be read.
    Error(Arc<std::io::Error>),
}

/// Check whether the shell's config initializes the backend identified by `marker`, and which
/// of `flags` its init line carries.
pub async fn verify_shell_config(
    shell_type: ShellType,
    marker: &str,
    backend_binary: &str,
    flags: &[&str],
) -> VerificationResult {
    let Some(config_path) = existing_config_file(shell_type) else {
        return VerificationResult::ConfigFileNotFound;
    };

    match ShellConfig::load(config_path) {
        Ok(config) => {
            if config.has_init(marker) {
                VerificationResult::Configured {
                    flags: config.enabled_flags(marker, flags),
                }
            } else if functional_test(shell_type, backend_binary).await {
                VerificationResult::FunctionalButNotInConfig
            } else {
                VerificationResult::NotConfigured
            }
        }
        Err(error) => VerificationResult::Error(Arc::new(error)),
    }
}

/// Whether the backend binary runs from a fresh shell of the given type.
async fn functional_test(shell_type: ShellType, backend_binary: &str) -> bool {
    let shell_flags: &[&str] = match shell_type {
        ShellType::Bash | ShellType::Zsh => &["-i", "-c"],
        ShellType::Fish => &["-c"],
    };

    Command::new(shell_type.binary())
        .args(shell_flags)
        .arg(format!("{backend_binary} --version"))
        .output()
        .await
        .is_ok_and(|output| output.status.success())
}
