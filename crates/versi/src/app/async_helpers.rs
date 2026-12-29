use std::time::Duration;

use log::debug;

use crate::error::AppError;

/// How long one attempt at a backend query or remote fetch may take.
pub(super) const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// How long installing a Node version or a backend may take.
pub(super) const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);

pub(super) async fn run_with_timeout<T, E>(
    timeout: Duration,
    timeout_operation: &'static str,
    future: impl Future<Output = Result<T, E>>,
    map_error: impl FnOnce(E) -> AppError,
) -> Result<T, AppError> {
    match tokio::time::timeout(timeout, future).await {
        Ok(result) => result.map_err(map_error),
        Err(_) => Err(AppError::timeout(timeout_operation, timeout.as_secs())),
    }
}

/// Run `operation`, and again after each of `delays` for as long as it fails. Returns the
/// last error when every attempt failed.
pub(super) async fn retry<T, Fut>(
    delays: &[Duration],
    mut operation: impl FnMut() -> Fut,
) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let mut result = operation().await;
    for delay in delays {
        let Err(error) = &result else { break };
        debug!("Retrying in {delay:?} after: {error}");
        tokio::time::sleep(*delay).await;
        result = operation().await;
    }
    result
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{retry, run_with_timeout};
    use crate::error::AppError;

    #[tokio::test]
    async fn run_with_timeout_gives_up_on_a_slow_operation() {
        let result = run_with_timeout(
            Duration::from_millis(10),
            "install",
            async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                Ok::<_, AppError>(())
            },
            |error| error,
        )
        .await;

        assert_eq!(
            result,
            Err(AppError::Timeout {
                operation: "install",
                seconds: 0,
            })
        );
    }

    #[tokio::test]
    async fn retry_stops_at_first_success_or_returns_last_error() {
        async fn run(retries: usize) -> (Result<u32, AppError>, u32) {
            let mut attempts = 0;
            let result = retry(&vec![Duration::ZERO; retries], || {
                attempts += 1;
                let attempt = attempts;
                async move {
                    if attempt < 3 {
                        Err(AppError::operation_failed("load", format!("#{attempt}")))
                    } else {
                        Ok(attempt)
                    }
                }
            })
            .await;
            (result, attempts)
        }

        assert_eq!(run(3).await, (Ok(3), 3));
        assert_eq!(
            run(1).await,
            (Err(AppError::operation_failed("load", "#2".to_string())), 2)
        );
    }
}
