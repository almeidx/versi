use std::path::Path;
use std::process::Output;

use tokio::process::Command;

use crate::error::BackendError;

#[must_use]
pub fn combine_error_output(stderr: &str, stdout: &str) -> String {
    let stderr = stderr.trim();
    let stdout = stdout.trim();

    match (stderr.is_empty(), stdout.is_empty()) {
        (true, _) => stdout.to_string(),
        (_, true) => stderr.to_string(),
        _ => format!("{stderr}\n{stdout}"),
    }
}

/// Convert a finished [`Output`] into its stdout, or an error merging stderr
/// and stdout so that diagnostics on either stream are preserved.
///
/// # Errors
///
/// Returns [`BackendError::CommandFailed`] when the process exited with a
/// non-zero status.
pub fn command_output_to_result(output: &Output) -> Result<String, BackendError> {
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }

    Err(BackendError::CommandFailed {
        stderr: combine_error_output(
            &String::from_utf8_lossy(&output.stderr),
            &String::from_utf8_lossy(&output.stdout),
        ),
    })
}

/// Run `<path> --version` and return the version it prints: the first word that starts with
/// a digit (`fnm 1.38.1` gives `1.38.1`).
pub async fn cli_version(path: &Path) -> Option<String> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .await
        .inspect_err(|error| log::debug!("Failed to run {} --version: {error}", path.display()))
        .ok()?;

    if !output.status.success() {
        log::debug!(
            "{} --version exited with {:?}",
            path.display(),
            output.status.code()
        );
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    use super::command_output_to_result;
    use crate::BackendError;

    fn output(code: i32, stdout: &[u8], stderr: &[u8]) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: stdout.to_vec(),
            stderr: stderr.to_vec(),
        }
    }

    fn failure(stdout: &[u8], stderr: &[u8]) -> BackendError {
        command_output_to_result(&output(1, stdout, stderr)).unwrap_err()
    }

    #[test]
    fn success_returns_stdout() {
        let result = command_output_to_result(&output(0, b"v20.11.0\n", b"ignored"));
        assert_eq!(result.unwrap(), "v20.11.0\n");
    }

    #[test]
    fn failure_reports_whichever_streams_have_output() {
        let failed = |stderr: &str| BackendError::CommandFailed {
            stderr: stderr.to_string(),
        };

        assert_eq!(failure(b"", b"not found\n"), failed("not found"));
        assert_eq!(failure(b"error detail\n", b""), failed("error detail"));
        assert_eq!(
            failure(b"stdout info\n", b"stderr info\n"),
            failed("stderr info\nstdout info")
        );
    }
}
