use versi_backend::ShellType;

use crate::error::AppError;

/// How the backend is set up in each installed shell, as Settings and onboarding show it.
#[derive(Debug, Default)]
pub struct ShellSetupState {
    pub checking: bool,
    pub shells: Vec<ShellSetup>,
}

#[derive(Debug)]
pub struct ShellSetup {
    pub shell_type: ShellType,
    pub status: ShellStatus,
    pub configuring: bool,
}

#[derive(Debug)]
pub enum ShellStatus {
    Configured,
    NotConfigured,
    /// The backend cannot be set up in this shell.
    Unsupported,
    NoConfigFile,
    FunctionalButNotInConfig,
    /// The config file could not be read.
    CheckFailed,
    ConfigureFailed(AppError),
}

impl ShellStatus {
    /// Whether the backend is usable from the shell.
    pub fn works(&self) -> bool {
        matches!(self, Self::Configured | Self::FunctionalButNotInConfig)
    }
}
