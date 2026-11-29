use std::path::Path;

use tokio::process::Command;
use versi_platform::HideWindow;

/// Runs `<path> --version`, strips `prefix`, and returns the version string.
pub async fn get_cli_version(path: &Path, prefix: &str) -> Option<String> {
    let output = Command::new(path)
        .arg("--version")
        .hide_window()
        .output()
        .await
        .inspect_err(|e| {
            log::debug!(
                "Failed to run {} --version at {}: {e}",
                prefix.trim(),
                path.display()
            );
        })
        .ok()?;

    if !output.status.success() {
        log::debug!(
            "{} --version exited with {:?} at {}",
            prefix.trim(),
            output.status.code(),
            path.display()
        );
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stdout = stdout.trim();
    Some(stdout.strip_prefix(prefix).unwrap_or(stdout).to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallerAttempt {
    pub label: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

#[derive(Debug, thiserror::Error)]
pub enum InstallerAttemptError {
    #[error("{label} failed to start: {source}")]
    LaunchFailed {
        label: &'static str,
        #[source]
        source: std::io::Error,
    },

    #[error("{label} exited with status {code}")]
    NonZeroExit { label: &'static str, code: String },
}

#[cfg(windows)]
pub async fn run_installer_attempt(
    attempt: &InstallerAttempt,
) -> Result<(), InstallerAttemptError> {
    let status = Command::new(attempt.program)
        .args(attempt.args)
        .hide_window()
        .status()
        .await
        .map_err(|source| InstallerAttemptError::LaunchFailed {
            label: attempt.label,
            source,
        })?;

    if status.success() {
        Ok(())
    } else {
        let code = status
            .code()
            .map_or_else(|| "unknown".to_string(), |code| code.to_string());
        Err(InstallerAttemptError::NonZeroExit {
            label: attempt.label,
            code,
        })
    }
}
