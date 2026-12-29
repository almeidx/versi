use std::time::{Duration, Instant};

use iced::Task;
use iced::task::Handle;

use crate::error::AppError;

/// The lifecycle of a request that a newer one can supersede: only the response to the newest
/// request counts. The request is aborted when it is superseded, cancelled, or when this state
/// is dropped.
#[derive(Debug, Default)]
pub struct FetchState {
    request_seq: u64,
    phase: Phase,
}

/// Where the newest request stands. `finished_at` is when a request last finished, if one ever
/// did; loading keeps it, so that cancelling leaves the time of the last check as it was.
#[derive(Debug)]
enum Phase {
    /// Nothing is in flight, and there is no failure to report.
    Idle { finished_at: Option<Instant> },
    Loading {
        /// Aborts the request when dropped.
        _request: Handle,
        finished_at: Option<Instant>,
    },
    /// The last request failed.
    Failed {
        finished_at: Instant,
        error: AppError,
    },
}

impl Default for Phase {
    fn default() -> Self {
        Self::Idle { finished_at: None }
    }
}

impl FetchState {
    /// Starts a request, abandoning the one in flight. `request` builds the task from the
    /// sequence number its response has to carry.
    pub fn start<M: 'static>(&mut self, request: impl FnOnce(u64) -> Task<M>) -> Task<M> {
        self.cancel();
        let (task, handle) = request(self.request_seq).abortable();
        self.phase = Phase::Loading {
            _request: handle.abort_on_drop(),
            finished_at: self.finished_at(),
        };
        task
    }

    /// Abandons the request in flight; a response that is already on its way will be stale.
    pub fn cancel(&mut self) {
        self.request_seq = self.request_seq.wrapping_add(1);
        if let Phase::Loading { finished_at, .. } = self.phase {
            self.phase = Phase::Idle { finished_at };
        }
    }

    /// Takes the response to request `request_seq` and returns its data. A stale response is
    /// dropped; the error of a failed one is kept until the next request.
    pub fn finish<T>(&mut self, request_seq: u64, result: Result<T, AppError>) -> Option<T> {
        if !self.is_loading() || request_seq != self.request_seq {
            return None;
        }
        let finished_at = Instant::now();
        match result {
            Ok(data) => {
                self.phase = Phase::Idle {
                    finished_at: Some(finished_at),
                };
                Some(data)
            }
            Err(error) => {
                log::debug!("{error}");
                self.phase = Phase::Failed { finished_at, error };
                None
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.phase, Phase::Loading { .. })
    }

    /// Why the last request failed, until the next one starts.
    pub fn error(&self) -> Option<&AppError> {
        match &self.phase {
            Phase::Failed { error, .. } => Some(error),
            Phase::Idle { .. } | Phase::Loading { .. } => None,
        }
    }

    /// Whether it is time to ask again: nothing is in flight, and the last request finished
    /// at least `interval` ago or none ever did. A failed request counts as finished.
    pub fn is_due(&self, interval: Duration) -> bool {
        !self.is_loading()
            && self
                .finished_at()
                .is_none_or(|finished_at| finished_at.elapsed() >= interval)
    }

    fn finished_at(&self) -> Option<Instant> {
        match self.phase {
            Phase::Idle { finished_at } | Phase::Loading { finished_at, .. } => finished_at,
            Phase::Failed { finished_at, .. } => Some(finished_at),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use iced::Task;

    use super::FetchState;
    use crate::error::AppError;

    /// Starts a request and returns its sequence number.
    fn start(fetch: &mut FetchState) -> u64 {
        let mut request_seq = 0;
        let _ = fetch.start(|seq| {
            request_seq = seq;
            Task::<()>::none()
        });
        request_seq
    }

    #[test]
    fn only_the_response_to_the_newest_request_is_accepted() {
        let mut fetch = FetchState::default();
        let stale = start(&mut fetch);
        let current = start(&mut fetch);

        assert_eq!(fetch.finish(stale, Ok(1)), None);
        assert!(fetch.is_loading());

        assert_eq!(fetch.finish(current, Ok(2)), Some(2));
        assert!(!fetch.is_loading());

        let error = AppError::operation_failed("test", "offline".to_string());
        assert_eq!(fetch.finish::<()>(current, Err(error)), None);
        assert!(fetch.error().is_none());
        assert_eq!(fetch.finish(current, Ok(3)), None);
    }

    #[test]
    fn a_failure_is_kept_until_the_next_request_and_counts_as_a_finished_check() {
        let mut fetch = FetchState::default();
        assert!(fetch.is_due(Duration::from_secs(3600)));

        let request = start(&mut fetch);
        assert!(!fetch.is_due(Duration::ZERO));
        let error = AppError::operation_failed("test", "offline".to_string());
        assert_eq!(fetch.finish::<()>(request, Err(error.clone())), None);

        assert_eq!(fetch.error(), Some(&error));
        assert!(!fetch.is_due(Duration::from_secs(3600)));
        assert!(fetch.is_due(Duration::ZERO));

        let request = start(&mut fetch);
        assert!(fetch.error().is_none());

        fetch.cancel();
        assert!(!fetch.is_loading());
        assert_eq!(fetch.finish(request, Ok(())), None);
    }

    #[test]
    fn a_cancelled_request_leaves_the_time_of_the_last_check_as_it_was() {
        let hour = Duration::from_secs(3600);
        let mut fetch = FetchState::default();

        start(&mut fetch);
        fetch.cancel();
        assert!(fetch.is_due(hour));

        let request = start(&mut fetch);
        assert_eq!(fetch.finish(request, Ok(())), Some(()));
        start(&mut fetch);
        fetch.cancel();
        assert!(!fetch.is_due(hour));

        let request = start(&mut fetch);
        let error = AppError::operation_failed("test", "offline".to_string());
        assert_eq!(fetch.finish::<()>(request, Err(error)), None);
        start(&mut fetch);
        fetch.cancel();
        assert!(!fetch.is_due(hour));
    }
}
