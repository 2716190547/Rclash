use std::future::Future;
use std::time::{Duration, Instant};

/// Windows `ERROR_PIPE_BUSY` win32 error code.
pub const ERROR_PIPE_BUSY: i32 = 231;

/// Retries an async Named Pipe open operation on `ERROR_PIPE_BUSY (231)` with
/// exponential backoff (`5ms` -> `100ms`) up to a `2s` total cap.
pub async fn retry_on_pipe_busy<T, F, Fut>(op: F) -> Result<T, std::io::Error>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, std::io::Error>>,
{
    retry_on_pipe_busy_with(op, Duration::from_secs(2), |err| {
        err.raw_os_error() == Some(ERROR_PIPE_BUSY)
    })
    .await
}

pub async fn retry_on_pipe_busy_with<T, F, Fut, P>(
    mut op: F,
    max_total: Duration,
    mut is_busy: P,
) -> Result<T, std::io::Error>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, std::io::Error>>,
    P: FnMut(&std::io::Error) -> bool,
{
    let start = Instant::now();
    let mut backoff = Duration::from_millis(5);
    let max_backoff = Duration::from_millis(100);

    loop {
        match op().await {
            Ok(val) => return Ok(val),
            Err(err) if is_busy(&err) && start.elapsed() < max_total => {
                let remaining = max_total.saturating_sub(start.elapsed());
                let sleep_for = backoff.min(remaining);
                if sleep_for.is_zero() {
                    return Err(err);
                }
                tokio::time::sleep(sleep_for).await;
                backoff = (backoff * 2).min(max_backoff);
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn retries_pipe_busy_until_success() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_c = attempts.clone();
        let res = retry_on_pipe_busy_with(
            move || {
                let n = attempts_c.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n < 3 {
                        Err(std::io::Error::from_raw_os_error(ERROR_PIPE_BUSY))
                    } else {
                        Ok(42usize)
                    }
                }
            },
            Duration::from_millis(500),
            |e| e.raw_os_error() == Some(ERROR_PIPE_BUSY),
        )
        .await;
        assert_eq!(res.unwrap(), 42);
        assert_eq!(attempts.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn stops_after_max_cap() {
        let res: Result<(), _> = retry_on_pipe_busy_with(
            || async { Err(std::io::Error::from_raw_os_error(ERROR_PIPE_BUSY)) },
            Duration::from_millis(30),
            |e| e.raw_os_error() == Some(ERROR_PIPE_BUSY),
        )
        .await;
        assert_eq!(res.unwrap_err().raw_os_error(), Some(ERROR_PIPE_BUSY));
    }
}
