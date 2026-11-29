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
    in_flight: Option<Handle>,
    /// Why the last finished request failed.
    pub error: Option<AppError>,
    finished_at: Option<Instant>,
}

impl FetchState {
    /// Starts a request, abandoning the one in flight. `request` builds the task from the
    /// sequence number its response has to carry.
    pub fn start<M: 'static>(&mut self, request: impl FnOnce(u64) -> Task<M>) -> Task<M> {
        self.cancel();
        self.error = None;
        let (task, handle) = request(self.request_seq).abortable();
        self.in_flight = Some(handle.abort_on_drop());
        task
    }

    /// Abandons the request in flight; a response that is already on its way will be stale.
    pub fn cancel(&mut self) {
        self.in_flight = None;
        self.request_seq = self.request_seq.wrapping_add(1);
    }

    /// Takes the response to request `request_seq` and returns its data. A stale response is
    /// dropped; a failed one is kept in `error`.
    pub fn finish<T>(&mut self, request_seq: u64, result: Result<T, AppError>) -> Option<T> {
        if request_seq != self.request_seq {
            return None;
        }
        self.in_flight = None;
        self.finished_at = Some(Instant::now());
        match result {
            Ok(data) => Some(data),
            Err(error) => {
                log::debug!("{error}");
                self.error = Some(error);
                None
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Whether it is time to ask again: nothing is in flight, and the last request finished
    /// at least `interval` ago or none ever did. A failed request counts as finished.
    pub fn is_due(&self, interval: Duration) -> bool {
        !self.is_loading()
            && self
                .finished_at
                .is_none_or(|finished_at| finished_at.elapsed() >= interval)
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
    }

    #[test]
    fn a_failure_is_kept_until_the_next_request_and_counts_as_a_finished_check() {
        let mut fetch = FetchState::default();
        assert!(fetch.is_due(Duration::from_secs(3600)));

        let request = start(&mut fetch);
        assert!(!fetch.is_due(Duration::ZERO));
        let error = AppError::operation_failed("test", "offline".to_string());
        assert_eq!(fetch.finish::<()>(request, Err(error.clone())), None);

        assert_eq!(fetch.error, Some(error));
        assert!(!fetch.is_due(Duration::from_secs(3600)));
        assert!(fetch.is_due(Duration::ZERO));

        let request = start(&mut fetch);
        assert!(fetch.error.is_none());

        fetch.cancel();
        assert!(!fetch.is_loading());
        assert_eq!(fetch.finish(request, Ok(())), None);
    }
}
