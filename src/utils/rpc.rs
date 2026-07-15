use std::{fmt::Debug, future::Future, time::Duration};

const MAX_ATTEMPTS: u32 = 5;
const INITIAL_BACKOFF: Duration = Duration::from_millis(200);

/// Retries an idempotent read. Never use this helper for transaction submission.
pub async fn retry_read<T, E, F, Fut>(mut operation: F) -> Result<T, E>
where
    E: Debug,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut attempt = 1;
    loop {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(error) if attempt < MAX_ATTEMPTS => {
                let delay = INITIAL_BACKOFF * 2_u32.pow(attempt - 1);
                tracing::warn!(
                    attempt,
                    ?error,
                    ?delay,
                    "idempotent RPC read failed; retrying"
                );
                tokio::time::sleep(delay).await;
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[tokio::test]
    async fn retries_until_an_idempotent_read_succeeds() {
        let attempts = AtomicUsize::new(0);
        let value = retry_read(|| async {
            let current = attempts.fetch_add(1, Ordering::SeqCst);
            if current < 2 {
                Err("transient")
            } else {
                Ok(42)
            }
        })
        .await
        .expect("eventual success");
        assert_eq!(value, 42);
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }
}
