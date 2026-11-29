use std::fs::{File, TryLockError};
use std::path::Path;

use thiserror::Error;
use versi_platform::AppPaths;

#[derive(Debug, Error)]
pub enum AcquireError {
    #[error("another Versi instance is already running")]
    AlreadyRunning,
    #[error("failed to resolve application paths: {0}")]
    Paths(#[from] versi_platform::AppPathsError),
    #[error("failed to lock the instance file: {0}")]
    Io(#[from] std::io::Error),
}

/// Holds the instance lock until it is dropped or the process exits.
pub struct SingleInstance {
    _lock_file: File,
}

impl SingleInstance {
    pub fn acquire() -> Result<Self, AcquireError> {
        let paths = AppPaths::new()?;
        paths.ensure_dirs()?;
        Self::acquire_at(&paths.data_dir.join("instance.lock"))
    }

    fn acquire_at(path: &Path) -> Result<Self, AcquireError> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;

        match file.try_lock() {
            Ok(()) => Ok(Self { _lock_file: file }),
            Err(TryLockError::WouldBlock) => Err(AcquireError::AlreadyRunning),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

/// Only Windows lets one process raise another's window.
pub fn bring_existing_window_to_front() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SW_RESTORE, SetForegroundWindow, ShowWindow,
        };

        // SAFETY: `find_versi_window` returns a HWND owned by the system.
        // `ShowWindow`/`SetForegroundWindow` are invoked only when a handle is
        // found.
        unsafe {
            if let Some(hwnd) = crate::windows_window::find_versi_window() {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AcquireError, SingleInstance};

    #[test]
    fn only_one_instance_holds_the_lock_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join("instance.lock");

        let first = SingleInstance::acquire_at(&lock_path).unwrap();
        assert!(matches!(
            SingleInstance::acquire_at(&lock_path),
            Err(AcquireError::AlreadyRunning)
        ));

        drop(first);
        assert!(SingleInstance::acquire_at(&lock_path).is_ok());
    }
}
