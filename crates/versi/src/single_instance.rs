use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use thiserror::Error;
use versi_core::auto_update::RESTARTED_ARG;

/// How long the process being replaced may take to exit. Its window closes at once, but iced
/// then waits, without a limit, for the blocking work in progress. The slowest known is a host
/// name lookup that no DNS server answers: 40 seconds, measured on Linux with two servers and a
/// search domain. More of either takes longer, and macOS has not been measured.
const HANDOVER_LIMIT: Duration = Duration::from_secs(120);
/// `File::lock` cannot time out, so a successor asks again this often.
const HANDOVER_POLL: Duration = Duration::from_millis(50);

/// How this process was started, which decides what a held lock means.
#[derive(Debug, Clone, Copy)]
pub enum Launch {
    /// By the user or at login: Versi is already running.
    Ordinary,
    /// By the Versi it replaces, which is still exiting.
    Successor { wait_limit: Duration },
}

impl Launch {
    pub fn from_args(mut args: impl Iterator<Item = OsString>) -> Self {
        if args.any(|arg| arg == RESTARTED_ARG) {
            Self::Successor {
                wait_limit: HANDOVER_LIMIT,
            }
        } else {
            Self::Ordinary
        }
    }
}

#[derive(Debug, Error)]
pub enum AcquireError {
    #[error("another Versi instance is already running")]
    AlreadyRunning,
    #[error("the previous Versi instance was still running after {} seconds", .0.as_secs())]
    HandoverTimedOut(Duration),
    #[error("failed to lock the instance file: {0}")]
    Io(#[from] std::io::Error),
}

/// Holds the instance lock until it is dropped or the process exits.
pub struct SingleInstance {
    _lock_file: File,
}

impl SingleInstance {
    /// A successor blocks until the lock is released or its limit runs out.
    pub fn acquire(lock_file: &Path, launch: Launch) -> Result<Self, AcquireError> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_file)?;

        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _lock_file: file }),
                Err(TryLockError::Error(error)) => return Err(error.into()),
                Err(TryLockError::WouldBlock) => match launch {
                    Launch::Ordinary => return Err(AcquireError::AlreadyRunning),
                    Launch::Successor { wait_limit } if started.elapsed() >= wait_limit => {
                        return Err(AcquireError::HandoverTimedOut(wait_limit));
                    }
                    Launch::Successor { .. } => std::thread::sleep(HANDOVER_POLL),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use versi_core::auto_update::RESTARTED_ARG;

    use super::{AcquireError, Launch, SingleInstance};

    fn launched_with(args: &[&str]) -> Launch {
        Launch::from_args(args.iter().map(Into::into))
    }

    #[test]
    fn only_one_instance_holds_the_lock_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join("instance.lock");
        let ordinary = launched_with(&["versi"]);

        let first = SingleInstance::acquire(&lock_path, ordinary).unwrap();
        let asked = Instant::now();
        assert!(matches!(
            SingleInstance::acquire(&lock_path, ordinary),
            Err(AcquireError::AlreadyRunning)
        ));
        assert!(asked.elapsed() < Duration::from_secs(5));

        drop(first);
        assert!(SingleInstance::acquire(&lock_path, ordinary).is_ok());
    }

    #[test]
    fn a_restarted_instance_takes_over_once_the_old_one_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join("instance.lock");

        let old = SingleInstance::acquire(&lock_path, launched_with(&["versi"])).unwrap();
        let exit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(old);
        });

        let successor =
            SingleInstance::acquire(&lock_path, launched_with(&["versi", RESTARTED_ARG]));
        assert!(successor.is_ok(), "{:?}", successor.err());
        exit.join().unwrap();
    }

    #[test]
    fn a_restarted_instance_gives_up_on_an_old_one_that_does_not_exit() {
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join("instance.lock");
        let wait_limit = Duration::from_millis(200);

        let _old = SingleInstance::acquire(&lock_path, Launch::Ordinary).unwrap();
        let asked = Instant::now();
        // On a thread of its own, so that a wait without an end fails the test.
        let (sender, outcome) = mpsc::channel();
        std::thread::spawn(move || {
            let launch = Launch::Successor { wait_limit };
            let _ = sender.send(SingleInstance::acquire(&lock_path, launch));
        });
        let outcome = outcome
            .recv_timeout(Duration::from_secs(10))
            .expect("the successor should have given up by now");
        assert!(matches!(outcome, Err(AcquireError::HandoverTimedOut(_))));
        assert!(asked.elapsed() >= wait_limit);
    }
}
