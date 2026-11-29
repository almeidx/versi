use std::process::Output;

use tokio::process::Command;
use versi_core::HideWindow;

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

/// Download `script_path` from the latest release of a GitHub repository
/// (verified through the GitHub Contents API) and run it with the platform's
/// script interpreter.
///
/// # Errors
///
/// Returns [`BackendError::InstallFailed`] when downloading or executing the
/// script fails.
pub async fn run_github_install_script(
    owner: &str,
    repo: &str,
    script_path: &str,
    label: &str,
) -> Result<(), BackendError> {
    let (extension, program, args): (_, _, &[&str]) = if cfg!(windows) {
        (
            "ps1",
            "powershell",
            &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        )
    } else {
        ("sh", "bash", &[])
    };

    let dest = versi_core::temp_script_path(label, extension)
        .map_err(|error| BackendError::install_failed("create temp script", error.to_string()))?;
    let result = async {
        versi_core::download_github_install_script(owner, repo, script_path, &dest)
            .await
            .map_err(|error| {
                BackendError::install_failed(
                    "download installer script",
                    format!("failed to download installer script from GitHub: {error}"),
                )
            })?;
        Command::new(program)
            .args(args)
            .arg(&dest)
            .hide_window()
            .status()
            .await
            .map_err(BackendError::from)
    }
    .await;
    let _ = tokio::fs::remove_file(&dest).await;

    if result?.success() {
        Ok(())
    } else {
        Err(BackendError::install_failed(
            "run installer script",
            format!("{label} installation script failed"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::process::{ExitStatus, Output};

    use super::command_output_to_result;
    use crate::BackendError;

    fn output(code: i32, stdout: &[u8], stderr: &[u8]) -> Output {
        #[cfg(unix)]
        let status = {
            use std::os::unix::process::ExitStatusExt;
            ExitStatus::from_raw(code << 8)
        };
        #[cfg(windows)]
        let status = {
            use std::os::windows::process::ExitStatusExt;
            ExitStatus::from_raw(code.unsigned_abs())
        };
        Output {
            status,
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
