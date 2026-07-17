//! Indexed hourly lookback windows derived from Subgraph time.

use eyre::Result;

use crate::api::the_graph::constants::SECONDS_PER_HOUR;

/// Compute the inclusive hourly aggregation window for a lookback length.
///
/// Given the Subgraph's indexed timestamp `T` and `lookback_hours = N`:
///
/// - `window_end` = floor(`T` / 3600) × 3600 (start of the current partial hour)
/// - `window_start` = `window_end` − (N − 1) × 3600
///
/// The window therefore includes the current incomplete hour plus the previous
/// N − 1 complete hours. It is **not** a second-precise rolling interval.
///
/// Returns `(window_start, window_end)` as Unix seconds.
///
/// # Errors
///
/// Returns an error if `lookback_hours` is zero or if arithmetic overflows.
pub fn hourly_window(indexed_timestamp_unix: i64, lookback_hours: u32) -> Result<(i64, i64)> {
    if lookback_hours == 0 {
        eyre::bail!("lookback_hours must be >= 1");
    }
    let window_end_hour = indexed_timestamp_unix
        .div_euclid(SECONDS_PER_HOUR)
        .checked_mul(SECONDS_PER_HOUR)
        .ok_or_else(|| eyre::eyre!("window_end_hour overflow"))?;
    let span = i64::from(lookback_hours - 1)
        .checked_mul(SECONDS_PER_HOUR)
        .ok_or_else(|| eyre::eyre!("lookback span overflow"))?;
    let window_start = window_end_hour
        .checked_sub(span)
        .ok_or_else(|| eyre::eyre!("window_start underflow"))?;
    Ok((window_start, window_end_hour))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hourly_window_includes_partial_current_hour() {
        let (start, end) = hourly_window(1_700_001_234, 24).expect("window");
        assert_eq!(end, 1_700_001_234_i64.div_euclid(3_600) * 3_600);
        assert_eq!(start, end - 23 * 3_600);
    }

    #[test]
    fn hourly_window_rejects_zero_lookback() {
        assert!(hourly_window(1_700_000_000, 0).is_err());
    }
}
