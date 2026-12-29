mod app_update;
mod environment;
mod fetch;
mod main;
mod modal;
mod onboarding;
mod operations;
mod selection;
mod shell;
mod ui;
mod window;

pub use app_update::{AppUpdateState, RestartBlocker};
pub use environment::{EnvironmentState, RefreshSpinner};
pub use fetch::FetchState;
pub use main::{MainState, NetworkStatus, RemoteData, RemoteKind, Update};
pub use modal::Modal;
pub use onboarding::{BackendInstall, OnboardingState, OnboardingStep};
pub use operations::{Operation, OperationQueue};
pub use selection::Selection;
pub use shell::{ShellChange, ShellSetup, ShellSetupState, ShellStatus, ShellWrite, ShellWriter};
pub use ui::{ContextMenu, MenuTarget, Notice, Overlay};
pub use window::WindowState;

#[derive(Debug)]
pub enum AppState {
    Loading,
    Onboarding(Box<OnboardingState>),
    Main(Box<MainState>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Versions,
    Settings,
    About,
}
