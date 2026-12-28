use std::path::PathBuf;

use async_trait::async_trait;
use log::{debug, info};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, RemoteVersion, ShellType, VersionManager,
    command_output_to_result, sanitize_terminal_text,
};

use crate::version::{parse_installed_versions, parse_remote_versions};

/// The directories nvm may be in, as far as the environment names them.
pub(crate) struct NvmDirs {
    /// `NVM_DIR`.
    nvm_dir: Option<PathBuf>,
    /// `nvm` in `XDG_CONFIG_HOME`.
    xdg_config: Option<PathBuf>,
    /// `~/.nvm`.
    home: Option<PathBuf>,
}

impl NvmDirs {
    pub(crate) fn from_env() -> Self {
        let var = |name| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Self {
            nvm_dir: var("NVM_DIR"),
            xdg_config: var("XDG_CONFIG_HOME").map(|config| config.join("nvm")),
            home: dirs::home_dir().map(|home| home.join(".nvm")),
        }
    }

    /// The one nvm's installer uses.
    pub(crate) fn install_dir(self) -> Option<PathBuf> {
        self.nvm_dir.or(self.xdg_config).or(self.home)
    }
}

/// An nvm installation, sourced from `nvm_dir`.
#[derive(Debug, Clone)]
pub struct NvmBackend {
    pub nvm_dir: PathBuf,
}

impl NvmBackend {
    #[must_use]
    pub fn detect() -> Option<Self> {
        let NvmDirs {
            nvm_dir,
            xdg_config,
            home,
        } = NvmDirs::from_env();
        [nvm_dir, home, xdg_config]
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
    fn shells_are_set_up_for_the_directory_the_installer_uses() {
        let install_dir = |nvm_dir: Option<&str>, xdg_config: Option<&str>| {
            NvmDirs {
                nvm_dir: nvm_dir.map(PathBuf::from),
                xdg_config: xdg_config.map(PathBuf::from),
                home: Some("/home/user/.nvm".into()),
            }
            .install_dir()
        };

        let xdg = Some("/home/user/.config/nvm");
        assert_eq!(install_dir(None, None), Some("/home/user/.nvm".into()));
        assert_eq!(install_dir(None, xdg), xdg.map(PathBuf::from));
        assert_eq!(install_dir(Some("/opt/nvm"), xdg), Some("/opt/nvm".into()));
    }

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
