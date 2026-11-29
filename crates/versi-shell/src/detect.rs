use std::path::PathBuf;
use which::which;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellType {
    Bash,
    Zsh,
    Fish,
}

impl ShellType {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            ShellType::Bash => "Bash",
            ShellType::Zsh => "Zsh",
            ShellType::Fish => "Fish",
        }
    }

    /// The shell's binary name, which is also how backends identify it.
    #[must_use]
    pub fn shell_arg(&self) -> &'static str {
        match self {
            ShellType::Bash => "bash",
            ShellType::Zsh => "zsh",
            ShellType::Fish => "fish",
        }
    }

    /// Config files this shell reads, most preferred first.
    pub(crate) fn config_files(self) -> Vec<PathBuf> {
        let files: &[&str] = match self {
            ShellType::Bash => &[".bashrc", ".bash_profile", ".profile"],
            ShellType::Zsh => &[".zshrc", ".zprofile"],
            ShellType::Fish => &[".config/fish/config.fish"],
        };
        dirs::home_dir().map_or_else(Vec::new, |home| {
            files.iter().map(|file| home.join(file)).collect()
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
    [ShellType::Bash, ShellType::Zsh, ShellType::Fish]
        .into_iter()
        .filter(|shell_type| which(shell_type.shell_arg()).is_ok())
        .map(|shell_type| ShellInfo {
            shell_type,
            config_file: shell_type.existing_config_file(),
        })
        .collect()
}
