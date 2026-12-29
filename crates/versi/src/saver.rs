//! Saving off the UI thread.

use std::sync::mpsc;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(250);

enum Job<T> {
    Save(T),
    /// Signalled once everything handed over before it is saved.
    Flush(mpsc::SyncSender<()>),
}

/// Saves values on a thread of its own, one at a time and in the order they were handed over,
/// so an older value never lands after a newer one.
pub struct BackgroundSaver<T> {
    jobs: mpsc::Sender<Job<T>>,
}

impl<T: Send + 'static> BackgroundSaver<T> {
    pub fn new(save: impl Fn(&T) + Send + 'static) -> Self {
        let (jobs, queue) = mpsc::channel::<Job<T>>();
        std::thread::spawn(move || {
            while let Ok(job) = queue.recv() {
                let flushed = match job {
                    Job::Flush(flushed) => Some(flushed),
                    Job::Save(mut value) => {
                        let flushed = loop {
                            match queue.recv_timeout(DEBOUNCE) {
                                Ok(Job::Save(newer)) => value = newer,
                                Ok(Job::Flush(flushed)) => break Some(flushed),
                                Err(_) => break None,
                            }
                        };
                        save(&value);
                        flushed
                    }
                };
                if let Some(flushed) = flushed {
                    let _ = flushed.send(());
                }
            }
        });
        Self { jobs }
    }

    /// Saves `value` shortly; values handed over in quick succession collapse into the newest.
    pub fn save_later(&self, value: T) {
        let _ = self.jobs.send(Job::Save(value));
    }

    /// Saves `value` before returning, superseding anything handed over earlier.
    pub fn save_now(&self, value: T) {
        self.save_later(value);
        self.flush();
    }

    /// Returns once everything handed over is saved.
    pub fn flush(&self) {
        let (flushed, wait) = mpsc::sync_channel(1);
        if self.jobs.send(Job::Flush(flushed)).is_ok() {
            let _ = wait.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::BackgroundSaver;

    #[test]
    fn save_now_lands_last_and_nothing_older_is_written_after_something_newer() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&written);
        let saver = BackgroundSaver::new(move |value: &u32| log.lock().unwrap().push(*value));

        saver.save_later(1);
        saver.save_later(2);
        saver.save_now(3);

        let written = written.lock().unwrap();
        assert_eq!(written.last(), Some(&3));
        assert!(written.is_sorted(), "{written:?}");
    }
}
