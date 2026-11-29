use std::path::Path;

use tokio::process::Command;

/// Runs `<path> --version`, strips `prefix`, and returns the version string.
pub async fn get_cli_version(path: &Path, prefix: &str) -> Option<String> {
    let output = Command::new(path)
        .arg("--version")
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
