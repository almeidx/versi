use std::path::PathBuf;
use which::which;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellType {
    Bash,
    Zsh,
    Fish,
    PowerShell,
    Cmd,
}

impl ShellType {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            ShellType::Bash => "Bash",
            ShellType::Zsh => "Zsh",
            ShellType::Fish => "Fish",
            ShellType::PowerShell => "PowerShell",
            ShellType::Cmd => "Command Prompt",
        }
    }

    #[must_use]
    pub fn shell_arg(&self) -> &'static str {
        match self {
            ShellType::Bash => "bash",
            ShellType::Zsh => "zsh",
            ShellType::Fish => "fish",
            ShellType::PowerShell => "powershell",
            ShellType::Cmd => "cmd",
        }
    }

    /// Config files this shell reads, most preferred first.
    pub(crate) fn config_files(self) -> Vec<PathBuf> {
        let (base, files): (_, &[&str]) = match self {
            ShellType::Bash => (dirs::home_dir(), &[".bashrc", ".bash_profile", ".profile"]),
            ShellType::Zsh => (dirs::home_dir(), &[".zshrc", ".zprofile"]),
            ShellType::Fish => (dirs::home_dir(), &[".config/fish/config.fish"]),
            #[cfg(windows)]
            ShellType::PowerShell => (
                dirs::document_dir(),
                &[
                    "PowerShell/Microsoft.PowerShell_profile.ps1",
                    "WindowsPowerShell/Microsoft.PowerShell_profile.ps1",
                ],
            ),
            #[cfg(not(windows))]
            ShellType::PowerShell => (
                dirs::home_dir(),
                &[".config/powershell/Microsoft.PowerShell_profile.ps1"],
            ),
            ShellType::Cmd => (None, &[]),
        };
        base.map_or_else(Vec::new, |base| {
            files.iter().map(|file| base.join(file)).collect()
        })
    }

    pub(crate) fn existing_config_file(self) -> Option<PathBuf> {
        self.config_files().into_iter().find(|path| path.exists())
    }
}

/// The shell's existing config file, or else the preferred one to create.
#[must_use]
pub fn get_or_create_config_path(shell_type: ShellType) -> Option<PathBuf> {
    shell_type
        .existing_config_file()
        .or_else(|| shell_type.config_files().into_iter().next())
}

#[derive(Debug, Clone)]
pub struct ShellInfo {
    pub shell_type: ShellType,
    pub config_file: Option<PathBuf>,
}

#[must_use]
pub fn detect_shells() -> Vec<ShellInfo> {
    let info = |shell_type: ShellType| ShellInfo {
        shell_type,
        config_file: shell_type.existing_config_file(),
    };
    let mut shells = Vec::new();

    #[cfg(unix)]
    for (binary, shell_type) in [
        ("bash", ShellType::Bash),
        ("zsh", ShellType::Zsh),
        ("fish", ShellType::Fish),
    ] {
        if which(binary).is_ok() {
            shells.push(info(shell_type));
        }
    }

    #[cfg(windows)]
    {
        let has_powershell = which("pwsh").is_ok()
            || which("powershell").is_ok()
            || PathBuf::from(
                std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string()),
            )
            .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
            .exists();
        if has_powershell {
            shells.push(info(ShellType::PowerShell));
        }
        shells.push(info(ShellType::Cmd));
    }

    shells
}
