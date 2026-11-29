//! Saving off the UI thread.

use std::sync::mpsc;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(250);

struct Job<T> {
    value: T,
    /// Signalled once the value is saved; set by [`BackgroundSaver::save_now`].
    saved: Option<mpsc::SyncSender<()>>,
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
            while let Ok(mut job) = queue.recv() {
                while job.saved.is_none()
                    && let Ok(newer) = queue.recv_timeout(DEBOUNCE)
                {
                    job = newer;
                }
                save(&job.value);
                if let Some(saved) = job.saved {
                    let _ = saved.send(());
                }
            }
        });
        Self { jobs }
    }

    /// Saves `value` shortly; values handed over in quick succession collapse into the newest.
    pub fn save_later(&self, value: T) {
        let _ = self.jobs.send(Job { value, saved: None });
    }

    /// Saves `value` before returning, superseding anything handed over earlier.
    pub fn save_now(&self, value: T) {
        let (saved, wait) = mpsc::sync_channel(1);
        let job = Job {
            value,
            saved: Some(saved),
        };
        if self.jobs.send(job).is_ok() {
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
