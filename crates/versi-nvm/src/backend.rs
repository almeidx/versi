use std::path::PathBuf;

use async_trait::async_trait;
use log::{debug, info};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, ManagerCapabilities, RemoteVersion,
    ShellInitOptions, VersionManager, command_output_to_result, sanitize_terminal_text,
};
use versi_platform::HideWindow;

use crate::version::{
    parse_unix_installed, parse_unix_remote, parse_windows_installed, parse_windows_remote,
};

/// An nvm installation: nvm-sh sourced from `nvm_dir`, or the nvm-windows
/// executable.
#[derive(Debug, Clone)]
pub enum NvmBackend {
    Unix { nvm_dir: PathBuf },
    Windows { nvm_exe: PathBuf },
}

impl NvmBackend {
    async fn execute(&self, nvm_args: &[&str]) -> Result<String, BackendError> {
        let mut cmd = match self {
            Self::Unix { nvm_dir } => {
                let script = "[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"; nvm \"$@\"";
                let mut cmd = Command::new("bash");
                cmd.args(["-c", script, "bash"])
                    .env("NVM_DIR", nvm_dir)
                    .env("TERM", "dumb")
                    .env("NO_COLOR", "1");
                cmd
            }
            Self::Windows { nvm_exe } => Command::new(nvm_exe),
        };
        let output = cmd
            .args(nvm_args)
            .hide_window()
            .kill_on_drop(true)
            .output()
            .await?;

        command_output_to_result(&output).map(|stdout| sanitize_terminal_text(&stdout))
    }

    /// The version of the nvm tool itself.
    pub(crate) async fn version(&self) -> Result<String, BackendError> {
        match self {
            Self::Unix { .. } => self.execute(&["--version"]).await,
            Self::Windows { .. } => self.execute(&["version"]).await,
        }
    }
}

#[async_trait]
impl VersionManager for NvmBackend {
    fn name(&self) -> &'static str {
        "nvm"
    }

    fn capabilities(&self) -> ManagerCapabilities {
        ManagerCapabilities::default()
    }

    async fn list_installed(&self) -> Result<Vec<InstalledVersion>, BackendError> {
        debug!("nvm: listing installed versions");
        let output = self.execute(&["list"]).await?;
        Ok(match self {
            Self::Unix { .. } => parse_unix_installed(&output),
            Self::Windows { .. } => parse_windows_installed(&output),
        })
    }

    async fn list_remote(&self) -> Result<Vec<RemoteVersion>, BackendError> {
        debug!("nvm: listing remote versions");
        Ok(match self {
            Self::Unix { .. } => parse_unix_remote(&self.execute(&["ls-remote"]).await?),
            Self::Windows { .. } => {
                parse_windows_remote(&self.execute(&["list", "available"]).await?)
            }
        })
    }

    async fn install(
        &self,
        version: &str,
        _progress_tx: mpsc::Sender<InstallProgress>,
    ) -> Result<(), BackendError> {
        info!("nvm: installing version {version}");
        self.execute(&["install", version]).await?;
        Ok(())
    }

    async fn uninstall(&self, version: &str) -> Result<(), BackendError> {
        info!("nvm: uninstalling version {version}");
        self.execute(&["uninstall", version]).await?;
        Ok(())
    }

    async fn set_default(&self, version: &str) -> Result<(), BackendError> {
        info!("nvm: setting default version to {version}");
        match self {
            Self::Unix { .. } => self.execute(&["alias", "default", version]).await?,
            Self::Windows { .. } => self.execute(&["use", version]).await?,
        };
        Ok(())
    }

    fn shell_init_command(&self, _shell: &str, _options: &ShellInitOptions) -> Option<String> {
        match self {
            Self::Unix { nvm_dir } => Some(format!(
                "export NVM_DIR=\"{}\" && [ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"",
                nvm_dir.display()
            )),
            Self::Windows { .. } => None,
        }
    }
}
