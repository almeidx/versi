use std::path::PathBuf;
use std::process::Stdio;

use async_trait::async_trait;
use log::{debug, error, info, trace};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, ManagerCapabilities, RemoteVersion,
    ShellInitOptions, VersionManager, combine_error_output, command_output_to_result,
    sanitize_terminal_text,
};
use versi_core::HideWindow;

use crate::version::{parse_installed_versions, parse_remote_versions};

#[derive(Debug, Clone)]
pub struct FnmBackend {
    path: PathBuf,
    data_dir: Option<PathBuf>,
}

impl FnmBackend {
    #[must_use]
    pub fn new(path: PathBuf, data_dir: Option<PathBuf>) -> Self {
        Self { path, data_dir }
    }

    /// Apply the settings shared by every process this backend spawns.
    fn configure(&self, cmd: &mut Command) {
        if let Some(dir) = &self.data_dir {
            debug!("Setting FNM_DIR={}", dir.display());
            cmd.env("FNM_DIR", dir);
        }
        cmd.kill_on_drop(true).hide_window();
    }

    async fn execute(&self, args: &[&str]) -> Result<String, BackendError> {
        debug!(
            "Executing fnm command: {} {}",
            self.path.display(),
            args.join(" ")
        );

        let mut cmd = Command::new(&self.path);
        cmd.args(args);
        self.configure(&mut cmd);
        let output = cmd.output().await?;

        debug!("fnm command exit status: {:?}", output.status);
        trace!("fnm stdout: {}", String::from_utf8_lossy(&output.stdout));
        if !output.stderr.is_empty() {
            trace!("fnm stderr: {}", String::from_utf8_lossy(&output.stderr));
        }

        command_output_to_result(&output).inspect_err(|err| {
            error!("fnm command failed: args={args:?}, error='{err}'");
        })
    }

    /// Build the install command, and report whether fnm's progress output
    /// arrives on stdout (through the `script` TTY wrapper) or on stderr.
    fn install_command(&self, version: &str) -> (Command, bool) {
        let use_tty_wrapper = cfg!(unix) && which::which("script").is_ok();
        info!("fnm: installing version {version} (TTY progress wrapper: {use_tty_wrapper})");
        let install_args = ["install", version, "--progress", "always"];

        let mut cmd = if !use_tty_wrapper {
            let mut cmd = Command::new(&self.path);
            cmd.args(install_args);
            cmd
        } else if cfg!(target_os = "macos") {
            // BSD script: script -q /dev/null command args...
            // It exits with the command's status.
            let mut cmd = Command::new("script");
            cmd.args(["-q", "/dev/null"])
                .arg(&self.path)
                .args(install_args);
            cmd
        } else {
            // util-linux script: script -q -e -c "command args..." /dev/null
            // Without -e it exits 0 even when the command fails.
            // Pass version via env var to avoid shell injection through single-quote breaking
            let shell_cmd = format!(
                "'{}' install \"$__VERSI_VERSION\" --progress always",
                self.path.display(),
            );
            let mut cmd = Command::new("script");
            cmd.env("__VERSI_VERSION", version);
            cmd.args(["-q", "-e", "-c", &shell_cmd, "/dev/null"]);
            cmd
        };

        self.configure(&mut cmd);
        (cmd, use_tty_wrapper)
    }
}

struct InstallProgressParser {
    progress_tx: mpsc::Sender<InstallProgress>,
    remainder: String,
    last_progress: Option<(u64, u64)>,
    sent_extracting: bool,
}

impl InstallProgressParser {
    fn new(progress_tx: mpsc::Sender<InstallProgress>) -> Self {
        Self {
            progress_tx,
            remainder: String::new(),
            last_progress: None,
            sent_extracting: false,
        }
    }

    fn feed_bytes(&mut self, chunk: &[u8]) {
        self.remainder.push_str(&String::from_utf8_lossy(chunk));

        while let Some(idx) = self.remainder.find(['\r', '\n']) {
            let line: String = self.remainder.drain(..=idx).collect();
            self.process_line(&line);
        }
    }

    fn process_line(&mut self, line: &str) {
        let Some(progress) = parse_download_progress(&sanitize_terminal_text(line)) else {
            return;
        };
        let (downloaded_bytes, total_bytes) = progress;

        if self.last_progress != Some(progress) {
            let _ = self.progress_tx.try_send(InstallProgress::Downloading {
                downloaded_bytes,
                total_bytes,
            });
            self.last_progress = Some(progress);
        }

        if downloaded_bytes >= total_bytes && !self.sent_extracting {
            let _ = self.progress_tx.try_send(InstallProgress::Extracting);
            self.sent_extracting = true;
        }
    }

    /// Flush the last partial line and report the post-download phases.
    fn finish(mut self) {
        let line = std::mem::take(&mut self.remainder);
        self.process_line(&line);

        if self.last_progress.is_some() {
            if !self.sent_extracting {
                let _ = self.progress_tx.try_send(InstallProgress::Extracting);
            }
            let _ = self.progress_tx.try_send(InstallProgress::Configuring);
        }
    }
}

async fn read_stream(
    mut stream: impl AsyncRead + Unpin,
    mut parser: Option<&mut InstallProgressParser>,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];

    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 {
            return Ok(bytes);
        }

        bytes.extend_from_slice(&chunk[..read]);
        if let Some(parser) = parser.as_deref_mut() {
            parser.feed_bytes(&chunk[..read]);
        }
    }
}

/// Parse a progress line such as `00:00:03 ███▌ 10.71 MiB/19.66 MiB (4.20 MiB/s, 2s)`
/// into `(downloaded_bytes, total_bytes)`.
fn parse_download_progress(line: &str) -> Option<(u64, u64)> {
    let (before, after) = line.split_once('/')?;

    let mut before = before.split_whitespace().rev();
    let downloaded_unit = before.next()?;
    let downloaded = parse_size(before.next()?, downloaded_unit)?;

    let mut after = after.split_whitespace();
    let total = parse_size(after.next()?, after.next()?)?;

    (total != 0).then_some((downloaded.min(total), total))
}

fn parse_size(value: &str, unit: &str) -> Option<u64> {
    let multiplier = match unit.trim_end_matches([',', ')', ']']) {
        "B" => 1.0,
        "KB" | "KiB" => 1024.0,
        "MB" | "MiB" => 1024.0 * 1024.0,
        "GB" | "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TB" | "TiB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };

    if !value.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "non-negative by construction; float-to-int casts saturate"
    )]
    let bytes = (value.parse::<f64>().ok()? * multiplier).round() as u64;
    Some(bytes)
}

#[async_trait]
impl VersionManager for FnmBackend {
    fn name(&self) -> &'static str {
        "fnm"
    }

    fn capabilities(&self) -> ManagerCapabilities {
        ManagerCapabilities {
            supports_auto_switch: true,
            supports_corepack: true,
            supports_resolve_engines: true,
        }
    }

    async fn list_installed(&self) -> Result<Vec<InstalledVersion>, BackendError> {
        debug!("fnm: listing installed versions");
        let output = self.execute(&["list"]).await?;
        Ok(parse_installed_versions(&output))
    }

    async fn list_remote(&self) -> Result<Vec<RemoteVersion>, BackendError> {
        debug!("fnm: listing remote versions");
        let output = self.execute(&["list-remote"]).await?;
        Ok(parse_remote_versions(&output))
    }

    async fn install(
        &self,
        version: &str,
        progress_tx: mpsc::Sender<InstallProgress>,
    ) -> Result<(), BackendError> {
        let (mut command, progress_on_stdout) = self.install_command(version);
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let mut parser = InstallProgressParser::new(progress_tx);
        let (stdout_parser, stderr_parser) = if progress_on_stdout {
            (Some(&mut parser), None)
        } else {
            (None, Some(&mut parser))
        };
        let (status, stdout, stderr) = tokio::join!(
            child.wait(),
            read_stream(stdout, stdout_parser),
            read_stream(stderr, stderr_parser),
        );
        let (status, stdout, stderr) = (status?, stdout?, stderr?);

        debug!("fnm install exit status: {status:?}");
        trace!("fnm install stdout: {}", String::from_utf8_lossy(&stdout));
        if !stderr.is_empty() {
            trace!("fnm install stderr: {}", String::from_utf8_lossy(&stderr));
        }

        if status.success() {
            parser.finish();
            Ok(())
        } else {
            // Through the TTY wrapper the error arrives as terminal output.
            let details = sanitize_terminal_text(&combine_error_output(
                &String::from_utf8_lossy(&stderr),
                &String::from_utf8_lossy(&stdout),
            ));
            error!("fnm install failed for {version}: {details}");
            Err(BackendError::CommandFailed { stderr: details })
        }
    }

    async fn uninstall(&self, version: &str) -> Result<(), BackendError> {
        info!("fnm: uninstalling version {version}");
        self.execute(&["uninstall", version]).await?;
        Ok(())
    }

    async fn set_default(&self, version: &str) -> Result<(), BackendError> {
        info!("fnm: setting default version to {version}");
        self.execute(&["default", version]).await?;
        Ok(())
    }

    fn shell_init_command(&self, shell: &str, options: &ShellInitOptions) -> Option<String> {
        let mut env = String::from("fnm env");
        for (flag, enabled) in [
            (" --use-on-cd", options.use_on_cd),
            (" --resolve-engines", options.resolve_engines),
            (" --corepack-enabled", options.corepack_enabled),
        ] {
            if enabled {
                env.push_str(flag);
            }
        }

        match shell {
            "bash" | "zsh" => Some(format!("eval \"$({env})\"")),
            "fish" => Some(format!("{env} | source")),
            "powershell" | "pwsh" => Some(format!("{env} | Out-String | Invoke-Expression")),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use tokio::sync::mpsc;

    use versi_backend::{InstallProgress, ShellInitOptions, VersionManager};

    use super::{FnmBackend, InstallProgressParser, parse_download_progress};

    fn shell_init_command(shell: &str, options: &ShellInitOptions) -> Option<String> {
        FnmBackend::new(PathBuf::from("fnm"), None).shell_init_command(shell, options)
    }

    #[test]
    fn shell_init_command_adds_enabled_flags_per_shell() {
        let options = ShellInitOptions {
            use_on_cd: true,
            resolve_engines: true,
            corepack_enabled: false,
        };
        assert_eq!(
            shell_init_command("bash", &options).as_deref(),
            Some("eval \"$(fnm env --use-on-cd --resolve-engines)\"")
        );

        let options = ShellInitOptions {
            use_on_cd: false,
            resolve_engines: false,
            corepack_enabled: true,
        };
        assert_eq!(
            shell_init_command("fish", &options).as_deref(),
            Some("fnm env --corepack-enabled | source")
        );

        let options = ShellInitOptions::default();
        assert_eq!(
            shell_init_command("pwsh", &options).as_deref(),
            Some("fnm env | Out-String | Invoke-Expression")
        );
        assert_eq!(shell_init_command("nu", &options), None);
    }

    #[test]
    fn parse_download_progress_extracts_downloaded_and_total_bytes() {
        let line = "00:00:03 \u{2588}\u{2588}\u{2588}\u{258c} 10.71 MiB/19.66 MiB (4.20 MiB/s, 2s)";

        assert_eq!(
            parse_download_progress(line),
            Some((11_230_249, 20_615_004))
        );
    }

    #[test]
    fn parser_emits_downloading_extracting_and_configuring() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut parser = InstallProgressParser::new(tx);

        parser.feed_bytes(b"00:00:00  1.00 MiB/2.00 MiB (4.00 MiB/s, 1s)\r");
        parser.feed_bytes(b"00:00:01  2.00 MiB/2.00 MiB (4.00 MiB/s, 0s)\r");
        parser.finish();

        let received: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert_eq!(
            received,
            [
                InstallProgress::Downloading {
                    downloaded_bytes: 1_048_576,
                    total_bytes: 2_097_152
                },
                InstallProgress::Downloading {
                    downloaded_bytes: 2_097_152,
                    total_bytes: 2_097_152
                },
                InstallProgress::Extracting,
                InstallProgress::Configuring,
            ]
        );
    }
}
