use crate::error::AppError;

use super::ShellSetupState;

#[derive(Debug, Default)]
pub struct OnboardingState {
    pub step: OnboardingStep,
    pub backend_installing: bool,
    pub confirming_unsafe_install: bool,
    pub install_error: Option<AppError>,
    pub shells: ShellSetupState,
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

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.position() + 1).copied()
    }

    pub fn previous(self) -> Option<Self> {
        Self::ALL.get(self.position().checked_sub(1)?).copied()
    }
}
