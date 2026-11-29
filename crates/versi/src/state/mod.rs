mod batch;
mod environment;
mod main;
mod modal;
mod onboarding;
mod operations;
mod ui;

pub use batch::Batch;
pub use environment::EnvironmentState;
pub use main::{AppUpdateState, MainState, NetworkStatus};
pub use modal::Modal;
pub use onboarding::{BackendOption, OnboardingState, OnboardingStep, ShellConfigStatus};
pub use operations::{Operation, OperationQueue};
pub use ui::{
    ContextMenu, MenuTarget, SettingsModalState, ShellSetupStatus, ShellVerificationStatus, Toast,
};

#[derive(Debug)]
pub enum AppState {
    Loading,
    Onboarding(OnboardingState),
    Main(Box<MainState>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Versions,
    Settings,
    About,
}
