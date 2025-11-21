/// Wraps RPC calls that might fail transiently.
/// Alchemy sometimes just fails on their server side so this will retry the operation
#[macro_export]
macro_rules! rpc_retry {
    ($action:expr) => {{
        use tokio::time::{Duration, sleep};

        let mut attempt = 0;
        let max_retries = 5;

        loop {
            attempt += 1;
            // The macro runs code and awaits it
            match $action.await {
                Ok(data) => break Ok(data),
                Err(e) => {
                    if attempt > max_retries {
                        // If failed too many times, return the error
                        break Err(e);
                    }

                    // backoff logging
                    let delay = Duration::from_millis(200 * 2u64.pow(attempt - 1));
                    eprintln!(
                        "⚠️ RPC Retry {}/{} due to error: {:?}",
                        attempt, max_retries, e
                    );
                    sleep(delay).await;
                }
            }
        }
    }};
}
