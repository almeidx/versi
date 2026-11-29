use std::fs::{File, TryLockError};
use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AcquireError {
    #[error("another Versi instance is already running")]
    AlreadyRunning,
    #[error("failed to lock the instance file: {0}")]
    Io(#[from] std::io::Error),
}

/// Holds the instance lock until it is dropped or the process exits.
pub struct SingleInstance {
    _lock_file: File,
}

impl SingleInstance {
    pub fn acquire(lock_file: &Path) -> Result<Self, AcquireError> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_file)?;

        match file.try_lock() {
            Ok(()) => Ok(Self { _lock_file: file }),
            Err(TryLockError::WouldBlock) => Err(AcquireError::AlreadyRunning),
            Err(TryLockError::Error(error)) => Err(error.into()),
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

        let first = SingleInstance::acquire(&lock_path).unwrap();
        assert!(matches!(
            SingleInstance::acquire(&lock_path),
            Err(AcquireError::AlreadyRunning)
        ));

        drop(first);
        assert!(SingleInstance::acquire(&lock_path).is_ok());
    }
}
