use std::collections::HashMap;

use versi_backend::{
    BackendDetection, BackendUpdate, InstallProgress, InstalledVersion, NodeVersion, RemoteVersion,
};
use versi_core::{AppUpdate, ReleaseSchedule, SecurityAdvisory, VersionMeta};
use versi_shell::ShellType;

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::settings::{AppUpdateBehavior, ThemeSetting, TrayBehavior};
use crate::state::{MenuTarget, Page};
use crate::tray::TrayMessage;

#[derive(Debug, Clone)]
pub enum Message {
    NoOp,
    InitTray,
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
    ShowContextMenu(MenuTarget),
    CloseContextMenu,
    ShowKeyboardShortcuts,
    /// Escape: close the menu or dialog, else clear the search, else return to Versions.
    CloseModal,

    // Remote data
    RetryRemoteData,
    RemoteVersionsFetched {
        request_seq: u64,
        result: Result<Vec<RemoteVersion>, AppError>,
    },
    ReleaseScheduleFetched {
        request_seq: u64,
        result: Box<Result<ReleaseSchedule, AppError>>,
    },
    VersionMetadataFetched {
        request_seq: u64,
        result: Box<Result<HashMap<String, VersionMeta>, AppError>>,
    },
    SecurityAdvisoriesFetched {
        request_seq: u64,
        result: Box<Result<HashMap<String, SecurityAdvisory>, AppError>>,
    },

    // Single operations
    StartInstall(NodeVersion),
    InstallProgress {
        version: NodeVersion,
        progress: InstallProgress,
    },
    InstallComplete {
        version: NodeVersion,
        result: Result<(), AppError>,
    },
    RequestUninstall(NodeVersion),
    UninstallComplete {
        version: NodeVersion,
        result: Result<(), AppError>,
    },
    SetDefault(NodeVersion),
    DefaultChanged {
        version: NodeVersion,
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

    ToastDismiss(usize),
    OpenChangelog(NodeVersion),
    OpenLink(String),
    CopyToClipboard(String),

    // Settings
    ThemeChanged(ThemeSetting),
    AppUpdateBehaviorChanged(AppUpdateBehavior),
    PreferredBackendChanged(BackendKind),
    TrayBehaviorChanged(TrayBehavior),
    StartMinimizedToggled(bool),
    LaunchAtLoginToggled(bool),
    ShellOptionUseOnCdToggled(bool),
    ShellOptionResolveEnginesToggled(bool),
    ShellOptionCorepackEnabledToggled(bool),
    ShellSetupChecked(Vec<(ShellType, versi_shell::VerificationResult)>),
    ConfigureShell(ShellType),
    ShellConfigured(ShellType, Result<(), AppError>),
    ShellFlagsUpdated,
    DebugLoggingToggled(bool),
    ClearLogFile,
    LogFileCleared,
    RevealLogFile,
    RevealSettingsFile,
    LogFileStatsLoaded(Option<u64>),

    // Onboarding
    OnboardingNext,
    OnboardingBack,
    OnboardingSelectBackend(BackendKind),
    OnboardingInstallBackend,
    OnboardingConfirmInstallBackend,
    OnboardingCancelInstallBackend,
    OnboardingBackendInstallResult(Result<(), AppError>),
    OnboardingConfigureShell(ShellType),
    OnboardingShellConfigResult(Result<(), AppError>),
    OnboardingComplete,

    // Window, tray and timers
    AnimationTick,
    Tick,
    WindowEvent(iced::window::Event),
    WindowOpened(iced::window::Id),
    CloseWindow,
    HideDockIcon,
    TrayEvent(TrayMessage),
    SystemThemeChanged(iced::theme::Mode),

    // App and backend updates
    AppUpdateChecked(Box<Result<Option<AppUpdate>, AppError>>),
    OpenAppUpdate,
    StartAppUpdate,
    AppUpdateProgress {
        downloaded: u64,
        total: u64,
    },
    AppUpdateExtracting,
    AppUpdateApplying,
    AppUpdateComplete(Box<Result<versi_core::auto_update::ApplyResult, AppError>>),
    RestartApp,
    BackendUpdateChecked(Box<Result<Option<BackendUpdate>, AppError>>),
    OpenBackendUpdate,
}

#[derive(Debug, Clone)]
pub struct InitResult {
    /// The backend to use, or `None` when no backend is installed.
    pub backend: Option<(BackendKind, BackendDetection)>,
    pub detected_backends: Vec<BackendKind>,
}
