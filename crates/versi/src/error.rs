use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppErrorDetail {
    #[error("{0}")]
    Message(String),
    #[error("{kind}: {message}")]
    Io {
        kind: std::io::ErrorKind,
        message: String,
    },
    #[error(transparent)]
    Backend(#[from] versi_backend::BackendError),
}

impl From<String> for AppErrorDetail {
    fn from(value: String) -> Self {
        Self::Message(value)
    }
}

impl From<&str> for AppErrorDetail {
    fn from(value: &str) -> Self {
        Self::Message(value.to_string())
    }
}

impl From<std::io::Error> for AppErrorDetail {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

// `versi_core` errors wrap `reqwest`/`io` errors that are not `Clone`, so they
// cross into messages as their rendered text.

impl From<versi_core::auto_update::AutoUpdateError> for AppErrorDetail {
    fn from(error: versi_core::auto_update::AutoUpdateError) -> Self {
        Self::Message(error.to_string())
    }
}

impl From<versi_core::MetadataError> for AppErrorDetail {
    fn from(error: versi_core::MetadataError) -> Self {
        Self::Message(error.to_string())
    }
}

impl From<versi_core::ScheduleError> for AppErrorDetail {
    fn from(error: versi_core::ScheduleError) -> Self {
        Self::Message(error.to_string())
    }
}

impl From<versi_core::SecurityAdvisoryError> for AppErrorDetail {
    fn from(error: versi_core::SecurityAdvisoryError) -> Self {
        Self::Message(error.to_string())
    }
}

impl From<versi_core::UpdateError> for AppErrorDetail {
    fn from(error: versi_core::UpdateError) -> Self {
        Self::Message(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppError {
    #[error("{operation} timed out after {seconds}s")]
    Timeout {
        operation: &'static str,
        seconds: u64,
    },
    #[error("No shell config file path found for {shell}")]
    ShellConfigPathNotFound { shell: &'static str },
    #[error("{shell} is not supported by this version manager")]
    ShellNotSupported { shell: &'static str },
    #[error("{shell} shell {action} failed: {details}")]
    ShellConfigFailed {
        shell: &'static str,
        action: &'static str,
        details: AppErrorDetail,
    },
    #[error("Failed to install backend {backend}: {details}")]
    BackendInstallFailed {
        backend: &'static str,
        details: AppErrorDetail,
    },
    #[error("{operation} failed: {details}")]
    OperationFailed {
        operation: &'static str,
        details: AppErrorDetail,
    },
    #[error("{operation} cancelled")]
    OperationCancelled { operation: &'static str },
    #[error("Failed to load versions: {details}")]
    EnvironmentLoadFailed { details: AppErrorDetail },
    #[error("{resource} fetch failed: {details}")]
    VersionFetchFailed {
        resource: &'static str,
        details: AppErrorDetail,
    },
    #[error("App update {phase} failed: {details}")]
    AutoUpdateFailed {
        phase: &'static str,
        details: AppErrorDetail,
    },
    #[error("{target} update check failed: {details}")]
    UpdateCheckFailed {
        target: &'static str,
        details: AppErrorDetail,
    },
}

impl AppError {
    pub fn timeout(operation: &'static str, seconds: u64) -> Self {
        Self::Timeout { operation, seconds }
    }

    pub fn operation_failed(operation: &'static str, details: impl Into<AppErrorDetail>) -> Self {
        Self::OperationFailed {
            operation,
            details: details.into(),
        }
    }

    pub fn operation_cancelled(operation: &'static str) -> Self {
        Self::OperationCancelled { operation }
    }

    pub fn environment_load_failed(details: impl Into<AppErrorDetail>) -> Self {
        Self::EnvironmentLoadFailed {
            details: details.into(),
        }
    }

    pub fn version_fetch_failed(
        resource: &'static str,
        details: impl Into<AppErrorDetail>,
    ) -> Self {
        Self::VersionFetchFailed {
            resource,
            details: details.into(),
        }
    }

    pub fn auto_update_failed(phase: &'static str, details: impl Into<AppErrorDetail>) -> Self {
        Self::AutoUpdateFailed {
            phase,
            details: details.into(),
        }
    }

    pub fn update_check_failed(target: &'static str, details: impl Into<AppErrorDetail>) -> Self {
        Self::UpdateCheckFailed {
            target,
            details: details.into(),
        }
    }
}
