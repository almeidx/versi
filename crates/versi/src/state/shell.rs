use iced::Task;
use versi_backend::ShellType;
use versi_shell::VerificationResult;

use crate::error::AppError;
use crate::message::Message;

use super::FetchState;

/// How the backend is set up in each installed shell, as Settings and onboarding show it.
#[derive(Debug, Default)]
pub struct ShellSetupState {
    check: FetchState,
    shells: Vec<ShellSetup>,
    /// Shells whose configuration ended while the check in flight was running. It may have read
    /// their config files before that, so it has nothing newer to say about them.
    configured_during_check: Vec<ShellType>,
}

#[derive(Debug)]
pub struct ShellSetup {
    pub shell_type: ShellType,
    pub status: ShellStatus,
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
    /// The config file is being written.
    Configuring,
    ConfigureFailed(AppError),
}

impl ShellStatus {
    /// Whether the backend is usable from the shell.
    pub fn works(&self) -> bool {
        matches!(self, Self::Configured | Self::FunctionalButNotInConfig)
    }

    /// Whether Versi can set the backend up in the shell now.
    pub fn can_configure(&self) -> bool {
        match self {
            Self::NotConfigured
            | Self::NoConfigFile
            | Self::CheckFailed
            | Self::ConfigureFailed(_) => true,
            Self::Configured
            | Self::Unsupported
            | Self::FunctionalButNotInConfig
            | Self::Configuring => false,
        }
    }
}

impl ShellSetupState {
    pub fn is_checking(&self) -> bool {
        self.check.is_loading()
    }

    pub fn shells(&self) -> &[ShellSetup] {
        &self.shells
    }

    /// Starts checking the shells, superseding a check in flight.
    pub fn start_check(&mut self, request: impl FnOnce(u64) -> Task<Message>) -> Task<Message> {
        self.configured_during_check.clear();
        self.check.start(request)
    }

    /// Takes the results of check `request_seq`, unless it is stale. `status_of` is asked only
    /// about the shells whose result counts: one that is being configured, or was during the
    /// check, keeps its status.
    pub fn finish_check(
        &mut self,
        request_seq: u64,
        results: Vec<(ShellType, VerificationResult)>,
        mut status_of: impl FnMut(ShellType, VerificationResult) -> ShellStatus,
    ) {
        let Some(results) = self.check.finish(request_seq, Ok(results)) else {
            return;
        };
        let configured = std::mem::take(&mut self.configured_during_check);
        let mut newer = std::mem::take(&mut self.shells);
        newer.retain(|shell| {
            matches!(shell.status, ShellStatus::Configuring)
                || configured.contains(&shell.shell_type)
        });

        self.shells = results
            .into_iter()
            .map(|(shell_type, result)| {
                match newer
                    .iter()
                    .position(|shell| shell.shell_type == shell_type)
                {
                    Some(index) => newer.swap_remove(index),
                    None => ShellSetup {
                        shell_type,
                        status: status_of(shell_type, result),
                    },
                }
            })
            .collect();
    }

    /// Marks the shell as being configured. Returns whether to go ahead: not when it is being
    /// configured already, or when there is nothing to set up.
    pub fn start_configuring(&mut self, shell_type: ShellType) -> bool {
        let shell = self
            .shells
            .iter_mut()
            .find(|shell| shell.shell_type == shell_type && shell.status.can_configure());
        let Some(shell) = shell else {
            return false;
        };
        shell.status = ShellStatus::Configuring;
        true
    }

    /// Takes the outcome of configuring the shell; ignored when it is not being configured.
    pub fn finish_configuring(&mut self, shell_type: ShellType, result: Result<(), AppError>) {
        let shell = self.shells.iter_mut().find(|shell| {
            shell.shell_type == shell_type && matches!(shell.status, ShellStatus::Configuring)
        });
        let Some(shell) = shell else {
            return;
        };
        shell.status = match result {
            Ok(()) => ShellStatus::Configured,
            Err(error) => ShellStatus::ConfigureFailed(error),
        };
        if self.check.is_loading() {
            self.configured_during_check.push(shell_type);
        }
    }
}
