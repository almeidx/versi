use versi_backend::{DetectedBackend, InstallProgress, InstalledVersion, NodeVersion, ShellType};
use versi_core::auto_update::UpdateProgress;
use versi_core::{AppUpdate, BackendUpdate};

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::settings::{AppUpdateBehavior, ThemeSetting, TrayBehavior};
use crate::state::{MenuTarget, Operation, Page, RemoteData, RemoteKind};
use crate::tray::TrayMessage;

#[derive(Debug, Clone)]
pub enum Message {
    /// Whether there is a tray host to show the icon; `startup` when the app is starting.
    TrayHostChecked {
        request_seq: u64,
        available: bool,
        startup: bool,
    },
    Initialized(Box<InitResult>),

    // Installed versions
    EnvironmentLoaded {
        request_seq: u64,
        result: Result<Vec<InstalledVersion>, AppError>,
    },
    RefreshEnvironment,

    // Navigation and selection
    Navigate(Page),
    FocusSearch,
    SearchChanged(String),
    LtsOnlyToggled(bool),
    HideInstalledToggled(bool),
    VersionGroupToggled {
        major: u32,
    },
    SelectVersion(NodeVersion),
    SelectPreviousVersion,
    SelectNextVersion,
    /// Install the selected version, or make it the default when it is installed.
    ActivateSelectedVersion,
    UninstallSelectedVersion,
    ShowVersionDetail(NodeVersion),
    CursorMoved(iced::Point),
    ListScrolled(iced::widget::scrollable::AbsoluteOffset),
    ShowContextMenu(MenuTarget),
    CloseContextMenu,
    ShowKeyboardShortcuts,
    /// Escape and the dialogs' own close buttons: close the menu or dialog, else return to
    /// Versions, else clear the search.
    Dismiss,

    // Remote data
    RetryRemoteData,
    RemoteFetched {
        kind: RemoteKind,
        request_seq: u64,
        result: Box<Result<RemoteData, AppError>>,
    },

    // Single operations
    StartInstall(NodeVersion),
    InstallProgress {
        version: NodeVersion,
        progress: InstallProgress,
    },
    RequestUninstall(NodeVersion),
    SetDefault(NodeVersion),
    OperationComplete {
        operation: Operation,
        result: Result<(), AppError>,
    },

    // Quick actions
    OpenUpdateAll,
    UpdateAllRemoveOldToggled(bool),
    ConfirmUpdateAll,
    UpdateMajor(u32),
    OpenCleanUp,
    CleanUpOlderToggled(bool),
    CleanUpEndOfLifeToggled(bool),
    ConfirmCleanUp,
    RequestRemoveOlder(u32),
    RequestRemoveMajor(u32),
    ConfirmRemove,
    CancelBatch,

    DismissNotice(usize),
    OpenChangelog(NodeVersion),
    OpenLink(String),
    CopyToClipboard(String),

    // Settings
    ThemeChanged(ThemeSetting),
    AppUpdateBehaviorChanged(AppUpdateBehavior),
    PreferredBackendChanged(BackendKind),
    TrayBehaviorChanged(TrayBehavior),
    StartMinimizedToggled(bool),
    DebugLoggingToggled(bool),
    ClearLogFile,
    RevealLogFile,
    RevealSettingsFile,
    LogFileStatsLoaded(Option<u64>),

    // Shell integration, from Settings and from onboarding
    /// A shell-init flag, by its `ShellFlag::key`.
    ShellFlagToggled(&'static str, bool),
    ShellSetupChecked {
        backend: BackendKind,
        request_seq: u64,
        results: Vec<(ShellType, versi_shell::VerificationResult)>,
    },
    ConfigureShell(ShellType),
    /// How the running write to the shell config files ended.
    ShellConfigWritten(Result<(), AppError>),

    // Onboarding
    OnboardingNext,
    OnboardingBack,
    OnboardingSelectBackend(BackendKind),
    OnboardingInstallBackend,
    OnboardingConfirmInstallBackend,
    OnboardingCancelInstallBackend,
    OnboardingBackendInstallResult(Result<(), AppError>),

    // Window, tray and timers
    AnimationTick,
    Tick,
    WindowEvent(iced::window::Id, iced::window::Event),
    WindowOpened(iced::window::Id),
    /// Whether the window was maximized when it was hidden.
    WindowMaximized(bool),
    CloseWindow,
    TrayEvent(TrayMessage),
    SystemThemeChanged(iced::theme::Mode),

    // App and backend updates
    AppUpdateChecked {
        request_seq: u64,
        result: Box<Result<Option<AppUpdate>, AppError>>,
    },
    OpenAppUpdate,
    StartAppUpdate,
    AppUpdateProgress(UpdateProgress),
    AppUpdateComplete(Box<Result<(), AppError>>),
    /// Restart into the installed update, once nothing holds it up any more.
    RestartApp,
    CancelRestart,
    BackendUpdateChecked {
        request_seq: u64,
        result: Box<Result<Option<BackendUpdate>, AppError>>,
    },
    OpenBackendUpdate,
}

impl Message {
    /// Whether an open context menu closes when the message arrives: on what the user does, but
    /// not on pointer movement, window events, or results and timers that arrive on their own.
    /// `ShowContextMenu` and `Dismiss` are left out because they look at what is open
    /// themselves. Every new message has to be put on one side.
    pub fn closes_context_menu(&self) -> bool {
        match self {
            Self::TrayHostChecked { .. }
            | Self::Initialized(_)
            | Self::EnvironmentLoaded { .. }
            | Self::CursorMoved(_)
            | Self::ListScrolled(_)
            | Self::ShowContextMenu(_)
            | Self::Dismiss
            | Self::RemoteFetched { .. }
            | Self::InstallProgress { .. }
            | Self::OperationComplete { .. }
            | Self::LogFileStatsLoaded(_)
            | Self::ShellSetupChecked { .. }
            | Self::ShellConfigWritten(_)
            | Self::OnboardingBackendInstallResult(_)
            | Self::AnimationTick
            | Self::Tick
            | Self::WindowEvent(..)
            | Self::WindowOpened(_)
            | Self::WindowMaximized(_)
            | Self::SystemThemeChanged(_)
            | Self::AppUpdateChecked { .. }
            | Self::AppUpdateProgress(_)
            | Self::AppUpdateComplete(_)
            | Self::BackendUpdateChecked { .. } => false,

            Self::RefreshEnvironment
            | Self::Navigate(_)
            | Self::FocusSearch
            | Self::SearchChanged(_)
            | Self::LtsOnlyToggled(_)
            | Self::HideInstalledToggled(_)
            | Self::VersionGroupToggled { .. }
            | Self::SelectVersion(_)
            | Self::SelectPreviousVersion
            | Self::SelectNextVersion
            | Self::ActivateSelectedVersion
            | Self::UninstallSelectedVersion
            | Self::ShowVersionDetail(_)
            | Self::CloseContextMenu
            | Self::ShowKeyboardShortcuts
            | Self::RetryRemoteData
            | Self::StartInstall(_)
            | Self::RequestUninstall(_)
            | Self::SetDefault(_)
            | Self::OpenUpdateAll
            | Self::UpdateAllRemoveOldToggled(_)
            | Self::ConfirmUpdateAll
            | Self::UpdateMajor(_)
            | Self::OpenCleanUp
            | Self::CleanUpOlderToggled(_)
            | Self::CleanUpEndOfLifeToggled(_)
            | Self::ConfirmCleanUp
            | Self::RequestRemoveOlder(_)
            | Self::RequestRemoveMajor(_)
            | Self::ConfirmRemove
            | Self::CancelBatch
            | Self::DismissNotice(_)
            | Self::OpenChangelog(_)
            | Self::OpenLink(_)
            | Self::CopyToClipboard(_)
            | Self::ThemeChanged(_)
            | Self::AppUpdateBehaviorChanged(_)
            | Self::PreferredBackendChanged(_)
            | Self::TrayBehaviorChanged(_)
            | Self::StartMinimizedToggled(_)
            | Self::DebugLoggingToggled(_)
            | Self::ClearLogFile
            | Self::RevealLogFile
            | Self::RevealSettingsFile
            | Self::ShellFlagToggled(..)
            | Self::ConfigureShell(_)
            | Self::OnboardingNext
            | Self::OnboardingBack
            | Self::OnboardingSelectBackend(_)
            | Self::OnboardingInstallBackend
            | Self::OnboardingConfirmInstallBackend
            | Self::OnboardingCancelInstallBackend
            | Self::CloseWindow
            | Self::TrayEvent(_)
            | Self::OpenAppUpdate
            | Self::StartAppUpdate
            | Self::RestartApp
            | Self::CancelRestart
            | Self::OpenBackendUpdate => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct InitResult {
    /// The backend to use, or `None` when no backend is installed.
    pub backend: Option<(BackendKind, DetectedBackend)>,
    pub detected_backends: Vec<BackendKind>,
}
