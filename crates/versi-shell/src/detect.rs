use std::path::PathBuf;

use versi_backend::ShellType;
use which::which;

/// Config files the shell reads, most preferred first.
fn config_files(shell_type: ShellType) -> Vec<PathBuf> {
    let files: &[&str] = match shell_type {
        ShellType::Bash => &[".bashrc", ".bash_profile", ".profile"],
        ShellType::Zsh => &[".zshrc", ".zprofile"],
        ShellType::Fish => &[".config/fish/config.fish"],
    };
    dirs::home_dir().map_or_else(Vec::new, |home| {
        files.iter().map(|file| home.join(file)).collect()
    })
}

pub(crate) fn existing_config_file(shell_type: ShellType) -> Option<PathBuf> {
    config_files(shell_type)
        .into_iter()
        .find(|path| path.exists())
}

/// The shell's existing config file, or else the preferred one to create.
#[must_use]
pub fn get_or_create_config_path(shell_type: ShellType) -> Option<PathBuf> {
    existing_config_file(shell_type).or_else(|| config_files(shell_type).into_iter().next())
}

#[derive(Debug, Clone)]
pub struct ShellInfo {
    pub shell_type: ShellType,
    pub config_file: Option<PathBuf>,
}

/// The supported shells installed on this machine.
#[must_use]
pub fn detect_shells() -> Vec<ShellInfo> {
    ShellType::ALL
        .into_iter()
        .filter(|shell_type| which(shell_type.binary()).is_ok())
        .map(|shell_type| ShellInfo {
            shell_type,
            config_file: existing_config_file(shell_type),
        })
        .collect()
}
