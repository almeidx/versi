use std::time::Duration;

use log::debug;

use crate::error::AppError;

/// How long one attempt at a backend query or remote fetch may take.
pub(super) const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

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

/// Run `operation` once per entry of `delays_secs`, waiting that long before
/// the attempt, until one succeeds. Returns the last error otherwise.
pub(super) async fn retry_with_delays<T, Fut>(
    operation_name: &'static str,
    delays_secs: &[u64],
    mut operation: impl FnMut() -> Fut,
) -> Result<T, AppError>
where
    Fut: Future<Output = Result<T, AppError>>,
{
    let mut result = Err(AppError::operation_failed(
        operation_name,
        "no attempts configured",
    ));

    for (attempt, &delay_secs) in delays_secs.iter().enumerate() {
        if delay_secs > 0 {
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
        }

        result = operation().await;
        match &result {
            Ok(_) => break,
            Err(error) => debug!("{operation_name} attempt {} failed: {error}", attempt + 1),
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{retry_with_delays, run_with_timeout};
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
    async fn retry_with_delays_stops_at_first_success_or_returns_last_error() {
        async fn run(delays: &[u64]) -> (Result<u32, AppError>, u32) {
            let mut attempts = 0;
            let result = retry_with_delays("load", delays, || {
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

        assert_eq!(run(&[0, 0, 0, 0]).await, (Ok(3), 3));
        assert_eq!(
            run(&[0, 0]).await,
            (Err(AppError::operation_failed("load", "#2".to_string())), 2)
        );
    }
}
