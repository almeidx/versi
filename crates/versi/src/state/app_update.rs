use versi_core::auto_update::UpdateProgress;
use versi_core::{AppUpdate, UpdateDownload};

use crate::error::AppError;

/// The update of Versi itself, from being found to being restarted into.
#[derive(Debug, Default)]
pub enum AppUpdateState {
    #[default]
    NoUpdate,
    Available(AppUpdate),
    InProgress {
        update: AppUpdate,
        progress: UpdateProgress,
    },
    /// Installed; the running process is still the old version.
    ReadyToRestart(AppUpdate),
    /// The user asked for the restart; it happens once nothing holds it up any more.
    RestartWhenIdle(AppUpdate),
    /// The new version was launched; this process is about to quit.
    Restarting(AppUpdate),
    Failed {
        update: AppUpdate,
        error: AppError,
    },
}

/// What a restart waits for: work it would cut off, or something the user has yet to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartBlocker {
    /// Backend detection or onboarding, which a restart would leave half-way. The restart can
    /// neither be called off nor report a failure there.
    Setup,
    /// This many operations are queued or running.
    Operations(usize),
    ShellWrites,
    /// An open dialog, whose answer may add work. The restart is called off when it closes
    /// without that.
    Dialog,
    /// A failure is being reported, and the report would go with the restart.
    FailureReport,
}

impl AppUpdateState {
    pub fn update(&self) -> Option<&AppUpdate> {
        match self {
            Self::NoUpdate => None,
            Self::Available(update)
            | Self::InProgress { update, .. }
            | Self::ReadyToRestart(update)
            | Self::RestartWhenIdle(update)
            | Self::Restarting(update)
            | Self::Failed { update, .. } => Some(update),
        }
    }

    /// Replaces the update on offer with `found`. One that has started installing stays, and so
    /// does a failure while the same release can be tried again.
    pub fn offer(&mut self, found: Option<AppUpdate>) {
        *self = match (std::mem::take(self), found) {
            (
                started @ (Self::InProgress { .. }
                | Self::ReadyToRestart(_)
                | Self::RestartWhenIdle(_)
                | Self::Restarting(_)),
                _,
            ) => started,
            (Self::Failed { update, error }, Some(found))
                if found.latest_version == update.latest_version && found.download.is_some() =>
            {
                Self::Failed {
                    update: found,
                    error,
                }
            }
            (_, Some(found)) => Self::Available(found),
            (_, None) => Self::NoUpdate,
        };
    }

    /// Starts installing the update on offer, or one that failed, and returns what to download.
    /// `None` when there is nothing to start or this platform has no download.
    pub fn start(&mut self) -> Option<UpdateDownload> {
        let (Self::Available(update) | Self::Failed { update, .. }) = self else {
            return None;
        };
        let download = update.download.clone()?;
        *self = Self::InProgress {
            update: update.clone(),
            progress: UpdateProgress::Downloading {
                downloaded: 0,
                total: download.size,
            },
        };
        Some(download)
    }

    pub fn advance(&mut self, to: UpdateProgress) {
        if let Self::InProgress { progress, .. } = self {
            *progress = to;
        }
    }

    pub fn finish(&mut self, result: Result<(), AppError>) {
        *self = match (std::mem::take(self), result) {
            (Self::InProgress { update, .. }, Ok(())) => Self::ReadyToRestart(update),
            (Self::InProgress { update, .. }, Err(error)) => Self::Failed { update, error },
            (other, _) => other,
        };
    }

    pub fn awaits_restart(&self) -> bool {
        matches!(self, Self::RestartWhenIdle(_))
    }

    pub fn is_restarting(&self) -> bool {
        matches!(self, Self::Restarting(_))
    }

    /// Asks for the restart into the installed update.
    pub fn request_restart(&mut self) {
        *self = match std::mem::take(self) {
            Self::ReadyToRestart(update) => Self::RestartWhenIdle(update),
            other => other,
        };
    }

    /// Ends the wait for the restart, because the user called it off or the launch failed.
    pub fn cancel_restart(&mut self) {
        *self = match std::mem::take(self) {
            Self::RestartWhenIdle(update) => Self::ReadyToRestart(update),
            other => other,
        };
    }

    /// Records that the installed update was launched, so that it is not launched again.
    pub fn launched(&mut self) {
        *self = match std::mem::take(self) {
            Self::RestartWhenIdle(update) => Self::Restarting(update),
            other => other,
        };
    }
}
