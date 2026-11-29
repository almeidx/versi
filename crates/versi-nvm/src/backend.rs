use std::path::PathBuf;

use async_trait::async_trait;
use log::{debug, info};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, ManagerCapabilities, RemoteVersion,
    ShellInitOptions, VersionManager, command_output_to_result, sanitize_terminal_text,
};

use crate::version::{parse_installed_versions, parse_remote_versions};

/// An nvm installation, sourced from `nvm_dir`.
#[derive(Debug, Clone)]
pub struct NvmBackend {
    pub nvm_dir: PathBuf,
}

impl NvmBackend {
    async fn execute(&self, nvm_args: &[&str]) -> Result<String, BackendError> {
        let script = "[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"; nvm \"$@\"";
        let output = Command::new("bash")
            .args(["-c", script, "bash"])
            .env("NVM_DIR", &self.nvm_dir)
            .env("TERM", "dumb")
            .env("NO_COLOR", "1")
            .args(nvm_args)
            .kill_on_drop(true)
            .output()
            .await?;

        command_output_to_result(&output).map(|stdout| sanitize_terminal_text(&stdout))
    }

    /// The version of the nvm tool itself.
    pub(crate) async fn version(&self) -> Result<String, BackendError> {
        self.execute(&["--version"]).await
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
        Ok(parse_installed_versions(&output))
    }

    async fn list_remote(&self) -> Result<Vec<RemoteVersion>, BackendError> {
        debug!("nvm: listing remote versions");
        let output = self.execute(&["ls-remote"]).await?;
        Ok(parse_remote_versions(&output))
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
        self.execute(&["alias", "default", version]).await?;
        Ok(())
    }

    /// nvm is a POSIX shell function; fish cannot source it, so there is no line to write.
    fn shell_init_command(&self, shell: &str, _options: &ShellInitOptions) -> Option<String> {
        matches!(shell, "bash" | "zsh").then(|| {
            format!(
                "export NVM_DIR=\"{}\" && [ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"",
                self.nvm_dir.display()
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_init_command_exists_only_for_shells_that_can_source_nvm() {
        let backend = NvmBackend {
            nvm_dir: PathBuf::from("/home/user/.nvm"),
        };
        let options = ShellInitOptions::default();

        let bash = backend.shell_init_command("bash", &options);
        assert!(bash.is_some_and(|line| line.contains("NVM_DIR=\"/home/user/.nvm\"")));
        assert!(backend.shell_init_command("zsh", &options).is_some());
        assert_eq!(backend.shell_init_command("fish", &options), None);
    }
}
