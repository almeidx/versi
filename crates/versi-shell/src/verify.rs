use crate::config::ShellConfig;
use crate::detect::ShellType;
use std::sync::Arc;
use tokio::process::Command;
use versi_backend::ShellInitOptions;
use versi_platform::HideWindow;

#[derive(Debug, Clone)]
pub enum VerificationResult {
    Configured(ShellInitOptions),
    NotConfigured,
    ConfigFileNotFound,
    FunctionalButNotInConfig,
    /// The config file exists but could not be read.
    Error(Arc<std::io::Error>),
}

pub async fn verify_shell_config(
    shell_type: ShellType,
    marker: &str,
    backend_binary: &str,
) -> VerificationResult {
    let Some(config_path) = shell_type.existing_config_file() else {
        return VerificationResult::ConfigFileNotFound;
    };

    match ShellConfig::load(config_path) {
        Ok(config) => {
            if config.has_init(marker) {
                VerificationResult::Configured(config.detect_options(marker))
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
    let (shell, flags): (_, &[&str]) = match shell_type {
        ShellType::Bash => ("bash", &["-i", "-c"]),
        ShellType::Zsh => ("zsh", &["-i", "-c"]),
        ShellType::Fish => ("fish", &["-c"]),
        ShellType::PowerShell if which::which("pwsh").is_ok() => ("pwsh", &["-Command"]),
        ShellType::PowerShell => ("powershell", &["-Command"]),
        ShellType::Cmd => return false,
    };

    Command::new(shell)
        .args(flags)
        .arg(format!("{backend_binary} --version"))
        .hide_window()
        .output()
        .await
        .is_ok_and(|output| output.status.success())
}
