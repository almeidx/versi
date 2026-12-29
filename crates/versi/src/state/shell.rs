use std::collections::VecDeque;
use std::sync::Arc;

use iced::Task;
use versi_backend::{ShellType, VersionManager};
use versi_shell::VerificationResult;

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::Message;
use crate::settings::AppSettings;

use super::FetchState;

/// How the backend is set up in each installed shell, as Settings and onboarding show it.
#[derive(Debug, Default)]
pub struct ShellSetupState {
    check: FetchState,
    shells: Vec<ShellSetup>,
    /// Writes for the backend that ended after the newest check started, and how. It may have
    /// read the config files before that, so it has nothing newer to say about what they changed.
    written_since_check: Vec<(ShellChange, Result<(), AppError>)>,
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
    /// The config file is being written, or will be once the writes before it have ended.
    Configuring,
    ConfigureFailed(AppError),
}

impl ShellStatus {
    fn after_setup(result: &Result<(), AppError>) -> Self {
        match result {
            Ok(()) => Self::Configured,
            Err(error) => Self::ConfigureFailed(error.clone()),
        }
    }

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
        self.written_since_check.clear();
        self.check.start(request)
    }

    /// Forgets the shells, for when another backend is chosen. The results of a check in flight
    /// stay stale even if the first backend is chosen again.
    pub fn reset(&mut self) {
        self.check.cancel();
        self.shells.clear();
        self.written_since_check.clear();
    }

    /// Takes the results of check `request_seq`, unless it is stale. `status_of` is asked only
    /// about the shells whose result counts: one that is being configured keeps its status, and
    /// one whose setup ended during the check has the outcome of that, even if it was not listed
    /// yet.
    ///
    /// Returns whether the flags in the results count: not when the check is stale, or when a
    /// write ended while it was running.
    pub fn finish_check(
        &mut self,
        request_seq: u64,
        results: Vec<(ShellType, VerificationResult)>,
        mut status_of: impl FnMut(ShellType, VerificationResult) -> ShellStatus,
    ) -> bool {
        let Some(results) = self.check.finish(request_seq, Ok(results)) else {
            return false;
        };
        let written = std::mem::take(&mut self.written_since_check);
        let before = std::mem::take(&mut self.shells);

        self.shells = results
            .into_iter()
            .map(|(shell_type, result)| {
                let is_configuring = before.iter().any(|shell| {
                    shell.shell_type == shell_type
                        && matches!(shell.status, ShellStatus::Configuring)
                });
                let setup = written
                    .iter()
                    .rfind(|(change, _)| *change == ShellChange::Setup(shell_type));
                let status = if is_configuring {
                    ShellStatus::Configuring
                } else if let Some((_, outcome)) = setup {
                    ShellStatus::after_setup(outcome)
                } else {
                    status_of(shell_type, result)
                };
                ShellSetup { shell_type, status }
            })
            .collect();
        written.is_empty()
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

    /// Takes the end of a write for the backend.
    pub fn finish_write(&mut self, change: ShellChange, result: &Result<(), AppError>) {
        self.written_since_check.push((change, result.clone()));
        if let ShellChange::Setup(shell_type) = change
            && let Some(shell) = self
                .shells
                .iter_mut()
                .find(|shell| shell.shell_type == shell_type)
        {
            shell.status = ShellStatus::after_setup(result);
        }
    }
}

/// What a write does to the user's shell config files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellChange {
    /// Bring the init line of every shell that is set up in line with the settings.
    Flags,
    /// Set the backend up in one shell.
    Setup(ShellType),
}

/// A write to the shell config files. It carries no flags: they are taken from the settings
/// when it starts, so one that had to wait writes the newest.
#[derive(Debug)]
pub struct ShellWrite {
    pub backend: BackendKind,
    pub manager: Arc<dyn VersionManager>,
    pub change: ShellChange,
}

impl ShellWrite {
    /// Every flag of the backend's init line, with whether `settings` have it on.
    pub fn flags(&self, settings: &AppSettings) -> Vec<(&'static str, bool)> {
        self.manager
            .shell_flags()
            .iter()
            .map(|flag| (flag.flag, settings.shell_flag(self.backend, flag)))
            .collect()
    }

    fn repeats(&self, other: &Self) -> bool {
        self.backend == other.backend && self.change == other.change
    }
}

/// The one writer of the shell config files. Every write loads, edits and replaces the same
/// files, so a write runs alone, to its end, while newer ones wait.
#[derive(Debug, Default)]
pub enum ShellWriter {
    #[default]
    Idle,
    Writing {
        current: ShellWrite,
        waiting: VecDeque<ShellWrite>,
    },
}

impl ShellWriter {
    pub fn current(&self) -> Option<&ShellWrite> {
        match self {
            Self::Idle => None,
            Self::Writing { current, .. } => Some(current),
        }
    }

    /// Whether a write for `backend` is running or waiting.
    pub fn is_writing_for(&self, backend: BackendKind) -> bool {
        match self {
            Self::Idle => false,
            Self::Writing { current, waiting } => {
                current.backend == backend || waiting.iter().any(|write| write.backend == backend)
            }
        }
    }

    /// Takes on a write. Returns whether it is the current one now and has to be started;
    /// otherwise it waits, or is covered by a write that is there already.
    pub fn request(&mut self, write: ShellWrite) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Writing {
                    current: write,
                    waiting: VecDeque::new(),
                };
                true
            }
            Self::Writing { current, waiting } => {
                // The running write may have the flags of before the change, but it does set
                // its shell up.
                let is_running =
                    matches!(write.change, ShellChange::Setup(_)) && write.repeats(current);
                if !is_running && !waiting.iter().any(|other| write.repeats(other)) {
                    waiting.push_back(write);
                }
                false
            }
        }
    }

    /// Ends the current write and returns it. The write that waited longest is the current one
    /// now and has to be started.
    pub fn finish(&mut self) -> Option<ShellWrite> {
        match std::mem::take(self) {
            Self::Idle => None,
            Self::Writing {
                current,
                mut waiting,
            } => {
                if let Some(next) = waiting.pop_front() {
                    *self = Self::Writing {
                        current: next,
                        waiting,
                    };
                }
                Some(current)
            }
        }
    }
}
