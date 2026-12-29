use std::mem;

use crate::backend_kind::BackendKind;
use crate::error::AppError;

use super::{ShellSetupState, ShellStatus};

/// First-run setup. The step and the installer only move through the methods here, so an
/// installer runs, or waits for confirmation, on the install step alone.
#[derive(Debug, Default)]
pub struct OnboardingState {
    step: OnboardingStep,
    install: BackendInstall,
    pub shells: ShellSetupState,
}

/// Where installing the chosen backend stands.
#[derive(Debug, Default)]
pub enum BackendInstall {
    /// No installer for the chosen backend is waiting for confirmation, running or failed.
    #[default]
    Idle,
    /// Waiting for the user to accept the unverified installer.
    Confirming {
        /// Shown again if the user cancels the retry.
        previous_failure: Option<AppError>,
    },
    Running,
    Failed(AppError),
}

impl OnboardingState {
    pub fn step(&self) -> OnboardingStep {
        self.step
    }

    pub fn install(&self) -> &BackendInstall {
        &self.install
    }

    /// Whether the current step is done. `chosen` is the backend the user picked, if any.
    /// The install step can be passed without installing, but not past a failure.
    pub fn can_continue(&self, chosen: Option<BackendKind>) -> bool {
        match self.step {
            OnboardingStep::Welcome => true,
            OnboardingStep::SelectBackend => chosen.is_some(),
            OnboardingStep::InstallBackend => matches!(self.install, BackendInstall::Idle),
            OnboardingStep::ConfigureShell => self.is_complete(),
        }
    }

    /// Whether the last step is done: the backend works in a shell, or there is no shell to
    /// set it up in.
    pub fn is_complete(&self) -> bool {
        self.step == OnboardingStep::ConfigureShell
            && (self.no_shell_can_be_set_up()
                || self
                    .shells
                    .shells()
                    .iter()
                    .any(|shell| shell.status.works()))
    }

    /// Whether the shell check is done and left nothing to set up. A shell whose config file
    /// could not be written counts, as trying again may never help.
    pub fn no_shell_can_be_set_up(&self) -> bool {
        !self.shells.is_checking()
            && self.shells.shells().iter().all(|shell| {
                matches!(
                    shell.status,
                    ShellStatus::Unsupported | ShellStatus::ConfigureFailed(_)
                )
            })
    }

    /// Moves to the next step if the current one is done; returns whether it moved.
    pub fn advance(&mut self, chosen: Option<BackendKind>) -> bool {
        if self.can_continue(chosen)
            && let Some(next) = self.step.next()
        {
            self.step = next;
            true
        } else {
            false
        }
    }

    /// The step to go back to; none while an installer runs, as its result belongs to the
    /// install step and the chosen backend.
    pub fn previous_step(&self) -> Option<OnboardingStep> {
        if matches!(self.install, BackendInstall::Running) {
            None
        } else {
            self.step.previous()
        }
    }

    pub fn go_back(&mut self) {
        if let Some(previous) = self.previous_step() {
            self.cancel_install();
            self.step = previous;
        }
    }

    /// Whether `kind` may replace `current` as the chosen backend now. If it is a different
    /// one, what is known about installing `current` and about its shells no longer matters.
    pub fn choose_backend(&mut self, kind: BackendKind, current: Option<BackendKind>) -> bool {
        if self.step != OnboardingStep::SelectBackend {
            return false;
        }
        if current.is_some_and(|current| current != kind) {
            self.install = BackendInstall::Idle;
            self.shells.reset();
        }
        true
    }

    /// Asks the user to confirm running the installer.
    pub fn request_install(&mut self) {
        if self.step != OnboardingStep::InstallBackend {
            return;
        }
        self.install = match mem::take(&mut self.install) {
            BackendInstall::Idle => BackendInstall::Confirming {
                previous_failure: None,
            },
            BackendInstall::Failed(error) => BackendInstall::Confirming {
                previous_failure: Some(error),
            },
            unchanged => unchanged,
        };
    }

    /// Withdraws the request to run the installer.
    pub fn cancel_install(&mut self) {
        self.install = match mem::take(&mut self.install) {
            BackendInstall::Confirming { previous_failure } => {
                previous_failure.map_or(BackendInstall::Idle, BackendInstall::Failed)
            }
            unchanged => unchanged,
        };
    }

    /// Returns whether to run the installer: only once per confirmation.
    pub fn start_install(&mut self) -> bool {
        let confirmed = matches!(self.install, BackendInstall::Confirming { .. });
        if confirmed {
            self.install = BackendInstall::Running;
        }
        confirmed
    }

    /// Takes the result of the running installer; returns whether it led to the next step.
    pub fn finish_install(&mut self, result: Result<(), AppError>) -> bool {
        if !matches!(self.install, BackendInstall::Running) {
            return false;
        }
        match result {
            Ok(()) => {
                self.install = BackendInstall::Idle;
                self.step = OnboardingStep::ConfigureShell;
                true
            }
            Err(error) => {
                self.install = BackendInstall::Failed(error);
                false
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum OnboardingStep {
    #[default]
    Welcome,
    SelectBackend,
    InstallBackend,
    ConfigureShell,
}

impl OnboardingStep {
    /// The steps in the order they are walked through.
    pub const ALL: [Self; 4] = [
        Self::Welcome,
        Self::SelectBackend,
        Self::InstallBackend,
        Self::ConfigureShell,
    ];

    pub fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|step| *step == self)
            .expect("ALL lists every step")
    }

    fn next(self) -> Option<Self> {
        Self::ALL.get(self.position() + 1).copied()
    }

    fn previous(self) -> Option<Self> {
        Self::ALL.get(self.position().checked_sub(1)?).copied()
    }
}
