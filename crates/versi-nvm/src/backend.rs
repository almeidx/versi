use std::path::PathBuf;

use async_trait::async_trait;
use log::{debug, info};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, RemoteVersion, ShellType, VersionManager,
    command_output_to_result, env_dir, sanitize_terminal_text,
};

use crate::version::{parse_installed_versions, parse_remote_versions};

/// Where nvm's installer puts it.
pub(crate) fn install_dir() -> Option<PathBuf> {
    env_dir("NVM_DIR")
        .or_else(|| env_dir("XDG_CONFIG_HOME").map(|config| config.join("nvm")))
        .or_else(|| dirs::home_dir().map(|home| home.join(".nvm")))
}

/// An nvm installation, sourced from `nvm_dir`.
#[derive(Debug, Clone)]
pub struct NvmBackend {
    pub nvm_dir: PathBuf,
}

impl NvmBackend {
    #[must_use]
    pub fn detect() -> Option<Self> {
        [
            env_dir("NVM_DIR"),
            dirs::home_dir().map(|home| home.join(".nvm")),
            env_dir("XDG_CONFIG_HOME").map(|config| config.join("nvm")),
        ]
        .into_iter()
        .flatten()
        .find(|dir| dir.join("nvm.sh").exists())
        .map(|nvm_dir| Self { nvm_dir })
    }

    async fn execute(&self, nvm_args: &[&str]) -> Result<String, BackendError> {
        let script = "[ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"; nvm \"$@\"";
        let output = Command::new("bash")
            .args(["-c", script, "bash"])
            .env("NVM_DIR", &self.nvm_dir)
            // nvm 0.41 and later leaves alpha releases out of everything unless asked for them.
            .env("NVM_ONLY", "alpha,lts,non-lts,iojs")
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
        // The user's shells leave alpha releases out, so an alias to one resolves there only if
        // the alias itself asks for them. nvm before 0.41 rejects the option, and does not need
        // it.
        if version.contains("-alpha.")
            && self
                .execute(&["alias", "default", "--only=alpha", version])
                .await
                .is_ok()
        {
            return Ok(());
        }
        self.execute(&["alias", "default", version]).await?;
        Ok(())
    }

    fn shell_config_marker(&self) -> &'static str {
        "NVM_DIR"
    }

    /// nvm is a POSIX shell function; fish cannot source it, so there is no line to write.
    fn shell_init_command(&self, shell: ShellType) -> Option<String> {
        match shell {
            ShellType::Bash | ShellType::Zsh => Some(format!(
                "export NVM_DIR=\"{}\" && [ -s \"$NVM_DIR/nvm.sh\" ] && \\. \"$NVM_DIR/nvm.sh\"",
                self.nvm_dir.display()
            )),
            ShellType::Fish => None,
        }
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

        let bash = backend.shell_init_command(ShellType::Bash);
        assert!(bash.is_some_and(|line| line.contains("NVM_DIR=\"/home/user/.nvm\"")));
        assert!(backend.shell_init_command(ShellType::Zsh).is_some());
        assert_eq!(backend.shell_init_command(ShellType::Fish), None);
    }
}
