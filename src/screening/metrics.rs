//! Pure pool-hour aggregation and general market metrics.
//!
//! Converts normalized [`PoolHourRecord`] rows into sorted
//! [`PoolMarketSnapshot`] values. There is no HTTP, RPC, or CLI I/O here.
//!
//! ## Gross fee APR
//!
//! `gross_fee_apr_percent` is a **crude fee-over-TVL annualization** used only
//! for ranking and research screens. It is **not** expected LP return: it
//! ignores impermanent loss, LVR, concentrated range, gas, slippage, and taxes.
//!
//! ## Sort order
//!
//! Controlled by [`PoolSortBy`]. Primary metric is always descending (highest
//! first). Optional metrics sort defined values before `None`. Full [`PoolKey`]
//! ascending is the final tie-break.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use clap::ValueEnum;
use eyre::{Context, Result};

use crate::{
    api::the_graph::{PoolHourRecord, constants::SECONDS_PER_HOUR},
    screening::types::{PoolKey, PoolMarketSnapshot, PoolWindowMetrics},
};

/// Primary ranking key for pool leaderboards (CLI `--sort-by`).
///
/// Default remains gross APR until a passing `learn validate` flips the shipped
/// default to [`PoolSortBy::NetEdge`] (R6 two-stage landing). Net edge is
/// selectable now via `--sort-by net-edge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum PoolSortBy {
    /// Gross fee APR percent (annualized fees/TVL). Default (pre-validation).
    #[default]
    Apr,
    /// Window volume USD.
    Volume,
    /// Window fees_usd / tvl_usd.
    #[value(name = "fees-tvl")]
    FeesTvl,
    /// Latest TVL USD.
    Tvl,
    /// Net edge rate `(fees + markout_30m.pnl) / tvl` (U3 Stage 4).
    #[value(name = "net-edge")]
    NetEdge,
}

/// Aggregate hourly rows into market snapshots for one indexed lookback window.
///
/// `window_start_unix` / `window_end_unix` must match
/// [`crate::api::the_graph::hourly_window`] for `lookback_hours`: hour-aligned,
/// `start <= end`, and
/// `(end - start) / 3600 + 1 == lookback_hours`. Every row's
/// `period_start_unix` must fall inside that inclusive range.
///
/// # Errors
///
/// Invalid window/lookback, rows outside the window, non-finite sums/ratios,
/// transaction-count overflow, unrepresentable timestamps, or conflicting
/// duplicate hours for the same pool.
pub fn aggregate_pool_hours(
    rows: &[PoolHourRecord],
    window_start_unix: i64,
    window_end_unix: i64,
    lookback_hours: u32,
) -> Result<Vec<PoolMarketSnapshot>> {
    validate_window(window_start_unix, window_end_unix, lookback_hours)?;

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    for row in rows {
        ensure_row_in_window(row, window_start_unix, window_end_unix)?;
    }

    let window_start = unix_to_utc(window_start_unix, "window_start")?;
    let window_end = unix_to_utc(window_end_unix, "window_end")?;

    let mut groups: HashMap<PoolKey, Vec<&PoolHourRecord>> = HashMap::new();
    for row in rows {
        groups.entry(row.key).or_default().push(row);
    }

    let mut snapshots = Vec::with_capacity(groups.len());
    for (key, group) in groups {
        if group.is_empty() {
            eyre::bail!("internal error: empty pool group for {key:?}");
        }
        snapshots.push(aggregate_group(
            key,
            &group,
            window_start,
            window_end,
            lookback_hours,
        )?);
    }

    sort_pool_snapshots(&mut snapshots, PoolSortBy::Apr);
    Ok(snapshots)
}

/// Ensure window bounds are hour-aligned and consistent with `lookback_hours`.
fn validate_window(
    window_start_unix: i64,
    window_end_unix: i64,
    lookback_hours: u32,
) -> Result<()> {
    if lookback_hours == 0 {
        eyre::bail!("lookback_hours must be >= 1");
    }
    if window_start_unix > window_end_unix {
        eyre::bail!(
            "window_start_unix ({window_start_unix}) must be <= window_end_unix ({window_end_unix})"
        );
    }
    if window_start_unix.rem_euclid(SECONDS_PER_HOUR) != 0 {
        eyre::bail!("window_start_unix must be aligned to an hour boundary: {window_start_unix}");
    }
    if window_end_unix.rem_euclid(SECONDS_PER_HOUR) != 0 {
        eyre::bail!("window_end_unix must be aligned to an hour boundary: {window_end_unix}");
    }
    let span_hours = (window_end_unix - window_start_unix) / SECONDS_PER_HOUR;
    let bucket_count = span_hours
        .checked_add(1)
        .ok_or_else(|| eyre::eyre!("window bucket count overflow"))?;
    let expected = i64::from(lookback_hours);
    if bucket_count != expected {
        eyre::bail!(
            "window implies {bucket_count} hourly buckets but lookback_hours is {lookback_hours} \
             (expected window_end - window_start == (lookback_hours - 1) * {SECONDS_PER_HOUR})"
        );
    }
    Ok(())
}

fn ensure_row_in_window(
    row: &PoolHourRecord,
    window_start_unix: i64,
    window_end_unix: i64,
) -> Result<()> {
    let period = row.period_start_unix;
    if period.rem_euclid(SECONDS_PER_HOUR) != 0 {
        eyre::bail!(
            "period_start_unix must be hour-aligned for pool {}: {period}",
            row.key.address
        );
    }
    if period < window_start_unix || period > window_end_unix {
        eyre::bail!(
            "period_start_unix {period} for pool {} is outside window [{window_start_unix}, {window_end_unix}]",
            row.key.address
        );
    }
    Ok(())
}

fn aggregate_group(
    key: PoolKey,
    group: &[&PoolHourRecord],
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    lookback_hours: u32,
) -> Result<PoolMarketSnapshot> {
    let unique_hours = collapse_hours(group)?;
    if unique_hours.is_empty() {
        eyre::bail!("internal error: no unique hours for pool {}", key.address);
    }

    let newest = unique_hours
        .iter()
        .max_by(|a, b| {
            a.period_start_unix
                .cmp(&b.period_start_unix)
                .then_with(|| a.entity_id.cmp(&b.entity_id))
        })
        .copied()
        .expect("non-empty unique_hours");

    let mut volume_usd = 0.0_f64;
    let mut fees_usd = 0.0_f64;
    let mut transaction_count = 0_u64;
    for hour in &unique_hours {
        volume_usd += hour.volume_usd;
        fees_usd += hour.fees_usd;
        transaction_count = transaction_count
            .checked_add(hour.transaction_count)
            .ok_or_else(|| {
                eyre::eyre!(
                    "transaction_count overflow while aggregating pool {}",
                    key.address
                )
            })?;
    }
    ensure_finite(volume_usd, "volume_usd")?;
    ensure_finite(fees_usd, "fees_usd")?;
    ensure_finite(newest.tvl_usd, "tvl_usd")?;

    let tvl_usd = newest.tvl_usd;
    let volume_tvl_ratio = volume_tvl_ratio(volume_usd, tvl_usd)
        .wrap_err_with(|| format!("volume/TVL ratio failed for pool {}", key.address))?;
    let fees_tvl_ratio = fees_tvl_ratio(fees_usd, tvl_usd)
        .wrap_err_with(|| format!("fees/TVL ratio failed for pool {}", key.address))?;
    let gross_fee_apr_percent = gross_fee_apr_percent(fees_usd, tvl_usd, lookback_hours)
        .wrap_err_with(|| format!("gross fee APR calculation failed for pool {}", key.address))?;

    Ok(PoolMarketSnapshot {
        key,
        created_at: unix_to_utc(newest.created_at_unix, "created_at")?,
        token0: newest.token0.clone(),
        token1: newest.token1.clone(),
        fee_tier_ppm: newest.fee_tier_ppm,
        tick: newest.tick,
        sqrt_price_x96: newest.sqrt_price_x96,
        liquidity: newest.liquidity,
        metrics: PoolWindowMetrics {
            window_start,
            window_end,
            tvl_usd,
            volume_usd,
            fees_usd,
            transaction_count,
            volume_tvl_ratio,
            fees_tvl_ratio,
            gross_fee_apr_percent,
            composition: None,
            net_edge_rate: None,
        },
    })
}

/// Collapse rows that share `period_start_unix`; error on conflicting content.
fn collapse_hours<'a>(group: &[&'a PoolHourRecord]) -> Result<Vec<&'a PoolHourRecord>> {
    let mut by_period: HashMap<i64, &'a PoolHourRecord> = HashMap::new();
    for row in group {
        match by_period.entry(row.period_start_unix) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(*row);
            }
            std::collections::hash_map::Entry::Occupied(slot) => {
                if !hours_equivalent(slot.get(), row) {
                    eyre::bail!(
                        "conflicting duplicate hour for pool {} period {}",
                        row.key.address,
                        row.period_start_unix
                    );
                }
            }
        }
    }
    Ok(by_period.into_values().collect())
}

fn hours_equivalent(a: &PoolHourRecord, b: &PoolHourRecord) -> bool {
    a.key == b.key
        && a.period_start_unix == b.period_start_unix
        && a.created_at_unix == b.created_at_unix
        && a.token0 == b.token0
        && a.token1 == b.token1
        && a.fee_tier_ppm == b.fee_tier_ppm
        && a.tick == b.tick
        && a.sqrt_price_x96 == b.sqrt_price_x96
        && a.liquidity == b.liquidity
        && a.tvl_usd.to_bits() == b.tvl_usd.to_bits()
        && a.volume_usd.to_bits() == b.volume_usd.to_bits()
        && a.fees_usd.to_bits() == b.fees_usd.to_bits()
        && a.transaction_count == b.transaction_count
}

/// `volume / tvl` when TVL is strictly positive; errors if the quotient is non-finite.
fn volume_tvl_ratio(volume_usd: f64, tvl_usd: f64) -> Result<Option<f64>> {
    if tvl_usd <= 0.0 {
        return Ok(None);
    }
    if !volume_usd.is_finite() || !tvl_usd.is_finite() {
        eyre::bail!("volume_usd and tvl_usd must be finite for volume/TVL ratio");
    }
    let ratio = volume_usd / tvl_usd;
    if !ratio.is_finite() {
        eyre::bail!("volume_tvl_ratio is not finite: {ratio}");
    }
    Ok(Some(ratio))
}

/// Window `fees / tvl` when TVL is strictly positive; errors if the quotient is non-finite.
fn fees_tvl_ratio(fees_usd: f64, tvl_usd: f64) -> Result<Option<f64>> {
    if tvl_usd <= 0.0 {
        return Ok(None);
    }
    if !fees_usd.is_finite() || !tvl_usd.is_finite() {
        eyre::bail!("fees_usd and tvl_usd must be finite for fees/TVL ratio");
    }
    let ratio = fees_usd / tvl_usd;
    if !ratio.is_finite() {
        eyre::bail!("fees_tvl_ratio is not finite: {ratio}");
    }
    Ok(Some(ratio))
}

/// Crude fee/TVL annualization; `None` when TVL is not positive.
fn gross_fee_apr_percent(fees_usd: f64, tvl_usd: f64, lookback_hours: u32) -> Result<Option<f64>> {
    if lookback_hours == 0 {
        eyre::bail!("lookback_hours must be >= 1");
    }
    if tvl_usd <= 0.0 {
        return Ok(None);
    }
    if !fees_usd.is_finite() || !tvl_usd.is_finite() {
        eyre::bail!("fees_usd and tvl_usd must be finite for APR");
    }
    let apr = (fees_usd / tvl_usd) * (24.0 / f64::from(lookback_hours)) * 365.0 * 100.0;
    if !apr.is_finite() {
        eyre::bail!("gross_fee_apr_percent is not finite: {apr}");
    }
    Ok(Some(apr))
}

/// Stage 4 net-edge rate: `(fees_usd + markout_30m.pnl_usd) / tvl_usd`.
///
/// Returns `None` when TVL is not positive, any input is non-finite, or 30m
/// markout PnL is unavailable (R8 — never invent a neutral zero markout).
/// A finite rate of `0.0` is allowed when fees exactly offset markout PnL.
#[must_use]
pub fn compute_net_edge_rate(
    fees_usd: f64,
    tvl_usd: f64,
    markout_30m_pnl_usd: Option<f64>,
) -> Option<f64> {
    let pnl = markout_30m_pnl_usd?;
    if tvl_usd <= 0.0 {
        return None;
    }
    if !fees_usd.is_finite() || !tvl_usd.is_finite() || !pnl.is_finite() {
        return None;
    }
    let rate = (fees_usd + pnl) / tvl_usd;
    if rate.is_finite() { Some(rate) } else { None }
}

/// Set [`PoolWindowMetrics::net_edge_rate`] from fees, TVL, and composition.
pub fn attach_net_edge_rate(metrics: &mut crate::screening::types::PoolWindowMetrics) {
    let pnl = metrics
        .composition
        .as_ref()
        .and_then(|c| c.markout_30m.as_ref())
        .map(|h| h.pnl_usd);
    metrics.net_edge_rate = compute_net_edge_rate(metrics.fees_usd, metrics.tvl_usd, pnl);
}

/// Deterministic leaderboard ordering for `sort_by` (see module docs).
pub fn sort_pool_snapshots(pools: &mut [PoolMarketSnapshot], sort_by: PoolSortBy) {
    pools.sort_by(|a, b| {
        let primary = match sort_by {
            PoolSortBy::Apr => cmp_optional_f64_desc(
                a.metrics.gross_fee_apr_percent,
                b.metrics.gross_fee_apr_percent,
            )
            .then_with(|| b.metrics.fees_usd.total_cmp(&a.metrics.fees_usd)),
            PoolSortBy::Volume => b.metrics.volume_usd.total_cmp(&a.metrics.volume_usd),
            PoolSortBy::FeesTvl => {
                cmp_optional_f64_desc(a.metrics.fees_tvl_ratio, b.metrics.fees_tvl_ratio)
                    .then_with(|| b.metrics.fees_usd.total_cmp(&a.metrics.fees_usd))
            }
            PoolSortBy::Tvl => b.metrics.tvl_usd.total_cmp(&a.metrics.tvl_usd),
            PoolSortBy::NetEdge => {
                cmp_optional_f64_desc(a.metrics.net_edge_rate, b.metrics.net_edge_rate)
                    .then_with(|| b.metrics.fees_usd.total_cmp(&a.metrics.fees_usd))
            }
        };
        primary.then_with(|| a.key.cmp(&b.key))
    });
}

/// Defined values first, then higher values first; both `None` equal.
fn cmp_optional_f64_desc(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(a_v), Some(b_v)) => b_v.total_cmp(&a_v),
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn unix_to_utc(seconds: i64, field: &str) -> Result<DateTime<Utc>> {
    DateTime::<Utc>::from_timestamp(seconds, 0)
        .ok_or_else(|| eyre::eyre!("{field} timestamp out of range: {seconds}"))
}

fn ensure_finite(value: f64, field: &str) -> Result<()> {
    if value.is_finite() {
        Ok(())
    } else {
        eyre::bail!("{field} must be finite, got {value}")
    }
}

#[cfg(test)]
mod tests {
    use alloy::primitives::{Address, address, aliases::U160};

    use super::*;
    use crate::{
        chains::ChainName,
        screening::{DexProtocol, TokenMetadata},
    };

    /// Hour-aligned tip used by tests (`floor(1_700_000_000 / 3600) * 3600`).
    const TIP: i64 = 1_699_999_200;

    /// `(window_start, window_end)` consistent with `hourly_window` for `lookback`.
    fn window_bounds(window_end: i64, lookback_hours: u32) -> (i64, i64) {
        debug_assert_eq!(window_end.rem_euclid(SECONDS_PER_HOUR), 0);
        let start = window_end - i64::from(lookback_hours - 1) * SECONDS_PER_HOUR;
        (start, window_end)
    }

    fn pool_key(addr: Address) -> PoolKey {
        PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address: addr,
        }
    }

    fn pool_key_on(chain: ChainName, addr: Address) -> PoolKey {
        PoolKey {
            chain,
            protocol: DexProtocol::UniswapV3,
            address: addr,
        }
    }

    fn token(symbol: &str, decimals: u8, addr: Address) -> TokenMetadata {
        TokenMetadata {
            address: addr,
            symbol: symbol.to_string(),
            decimals,
        }
    }

    fn hour(
        key: PoolKey,
        period: i64,
        tvl: f64,
        volume: f64,
        fees: f64,
        txs: u64,
        tick: i32,
    ) -> PoolHourRecord {
        PoolHourRecord {
            key,
            entity_id: format!("{}-{period}", key.address),
            period_start_unix: period,
            created_at_unix: 1_600_000_000,
            token0: token(
                "USDC",
                6,
                address!("0x0000000000000000000000000000000000000001"),
            ),
            token1: token(
                "WETH",
                18,
                address!("0x0000000000000000000000000000000000000002"),
            ),
            fee_tier_ppm: 3_000,
            tick,
            sqrt_price_x96: U160::from(1_u64),
            liquidity: 100,
            tvl_usd: tvl,
            volume_usd: volume,
            fees_usd: fees,
            transaction_count: txs,
        }
    }

    #[test]
    fn empty_input_returns_empty_success() {
        let (start, end) = window_bounds(3_600, 24);
        let out = aggregate_pool_hours(&[], start, end, 24).expect("empty");
        assert!(out.is_empty());
    }

    #[test]
    fn single_hour_aggregation_and_24h_apr() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000aa"));
        let (start, end) = window_bounds(TIP, 24);
        let rows = [hour(key, end, 1_000.0, 100.0, 10.0, 5, -10)];
        let out = aggregate_pool_hours(&rows, start, end, 24).expect("agg");
        assert_eq!(out.len(), 1);
        let snap = &out[0];
        assert_eq!(snap.metrics.volume_usd, 100.0);
        assert_eq!(snap.metrics.fees_usd, 10.0);
        assert_eq!(snap.metrics.transaction_count, 5);
        assert_eq!(snap.metrics.tvl_usd, 1_000.0);
        assert_eq!(snap.metrics.volume_tvl_ratio, Some(0.1));
        assert_eq!(snap.metrics.fees_tvl_ratio, Some(0.01));
        // (10/1000) * (24/24) * 365 * 100 = 365
        assert_eq!(snap.metrics.gross_fee_apr_percent, Some(365.0));
        assert_eq!(snap.tick, -10);
    }

    #[test]
    fn multi_hour_sums_and_newest_spot_state() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000bb"));
        let (start, end) = window_bounds(TIP, 24);
        let older = end - SECONDS_PER_HOUR;
        let rows = [
            hour(key, end, 2_000.0, 50.0, 2.0, 1, 99),
            hour(key, older, 1_000.0, 100.0, 10.0, 5, -10),
        ];
        let out = aggregate_pool_hours(&rows, start, end, 24).expect("agg");
        assert_eq!(out.len(), 1);
        let snap = &out[0];
        assert_eq!(snap.metrics.volume_usd, 150.0);
        assert_eq!(snap.metrics.fees_usd, 12.0);
        assert_eq!(snap.metrics.transaction_count, 6);
        assert_eq!(snap.metrics.tvl_usd, 2_000.0);
        assert_eq!(snap.tick, 99);
        assert_eq!(snap.metrics.volume_tvl_ratio, Some(150.0 / 2_000.0));
        assert_eq!(snap.metrics.fees_tvl_ratio, Some(12.0 / 2_000.0));
    }

    #[test]
    fn multiple_pools_produce_one_snapshot_each() {
        let a = pool_key(address!("0x00000000000000000000000000000000000000a1"));
        let b = pool_key(address!("0x00000000000000000000000000000000000000b2"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [
            hour(a, end, 100.0, 10.0, 1.0, 1, 1),
            hour(b, end, 200.0, 20.0, 2.0, 2, 2),
        ];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn zero_tvl_yields_none_ratios() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000cc"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [hour(key, end, 0.0, 50.0, 5.0, 3, 0)];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        assert_eq!(out[0].metrics.volume_usd, 50.0);
        assert_eq!(out[0].metrics.fees_usd, 5.0);
        assert_eq!(out[0].metrics.volume_tvl_ratio, None);
        assert_eq!(out[0].metrics.fees_tvl_ratio, None);
        assert_eq!(out[0].metrics.gross_fee_apr_percent, None);
    }

    #[test]
    fn non_24_hour_lookback_annualizes_with_24_over_n() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000dd"));
        let (start_24, end_24) = window_bounds(TIP, 24);
        let (start_12, end_12) = window_bounds(TIP, 12);
        let rows = [hour(key, TIP, 1_000.0, 0.0, 10.0, 0, 0)];
        let out_24 = aggregate_pool_hours(&rows, start_24, end_24, 24).expect("24");
        let out_12 = aggregate_pool_hours(&rows, start_12, end_12, 12).expect("12");
        let apr_24 = out_24[0].metrics.gross_fee_apr_percent.unwrap();
        let apr_12 = out_12[0].metrics.gross_fee_apr_percent.unwrap();
        assert!((apr_12 - apr_24 * 2.0).abs() < 1e-9);
    }

    #[test]
    fn identical_duplicate_hours_counted_once() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000ee"));
        let (start, end) = window_bounds(TIP, 1);
        let row = hour(key, end, 1_000.0, 100.0, 10.0, 5, 1);
        let rows = [row.clone(), row];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        assert_eq!(out[0].metrics.volume_usd, 100.0);
        assert_eq!(out[0].metrics.transaction_count, 5);
    }

    #[test]
    fn conflicting_duplicate_hours_error() {
        let key = pool_key(address!("0x00000000000000000000000000000000000000ff"));
        let (start, end) = window_bounds(TIP, 1);
        let mut a = hour(key, end, 1_000.0, 100.0, 10.0, 5, 1);
        let mut b = a.clone();
        b.volume_usd = 999.0;
        a.entity_id = "a".into();
        b.entity_id = "b".into();
        let err = aggregate_pool_hours(&[a, b], start, end, 1).expect_err("conflict");
        assert!(format!("{err:#}").contains("conflicting duplicate hour"));
    }

    #[test]
    fn sort_order_apr_then_fees_then_pool_key() {
        let low = pool_key(address!("0x0000000000000000000000000000000000000001"));
        let high = pool_key(address!("0x0000000000000000000000000000000000000002"));
        let zero_tvl = pool_key(address!("0x0000000000000000000000000000000000000003"));
        let fee_tie_a = pool_key(address!("0x0000000000000000000000000000000000000004"));
        let fee_tie_b = pool_key(address!("0x0000000000000000000000000000000000000005"));

        let (start, end) = window_bounds(TIP, 1);
        let rows = [
            hour(low, end, 1_000.0, 0.0, 1.0, 0, 0),
            hour(high, end, 1_000.0, 0.0, 20.0, 0, 0),
            hour(zero_tvl, end, 0.0, 0.0, 1_000.0, 0, 0),
            hour(fee_tie_b, end, 1_000.0, 0.0, 5.0, 0, 0),
            hour(fee_tie_a, end, 1_000.0, 0.0, 5.0, 0, 0),
        ];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        let addrs: Vec<_> = out.iter().map(|s| s.key.address).collect();
        assert_eq!(addrs[0], high.address);
        assert_eq!(addrs[1], fee_tie_a.address);
        assert_eq!(addrs[2], fee_tie_b.address);
        assert_eq!(addrs[3], low.address);
        assert_eq!(addrs[4], zero_tvl.address);
        assert!(out[4].metrics.gross_fee_apr_percent.is_none());
    }

    #[test]
    fn sort_by_volume_descending() {
        let a = pool_key(address!("0x0000000000000000000000000000000000000001"));
        let b = pool_key(address!("0x0000000000000000000000000000000000000002"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [
            hour(a, end, 1_000.0, 10.0, 1.0, 0, 0),
            hour(b, end, 1_000.0, 100.0, 1.0, 0, 0),
        ];
        let mut out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        sort_pool_snapshots(&mut out, PoolSortBy::Volume);
        assert_eq!(out[0].key.address, b.address);
        assert_eq!(out[1].key.address, a.address);
    }

    #[test]
    fn sort_by_tvl_descending() {
        let a = pool_key(address!("0x0000000000000000000000000000000000000001"));
        let b = pool_key(address!("0x0000000000000000000000000000000000000002"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [
            hour(a, end, 100.0, 50.0, 1.0, 0, 0),
            hour(b, end, 9_000.0, 50.0, 1.0, 0, 0),
        ];
        let mut out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        sort_pool_snapshots(&mut out, PoolSortBy::Tvl);
        assert_eq!(out[0].key.address, b.address);
    }

    #[test]
    fn sort_by_fees_tvl_descending() {
        let a = pool_key(address!("0x0000000000000000000000000000000000000001"));
        let b = pool_key(address!("0x0000000000000000000000000000000000000002"));
        let (start, end) = window_bounds(TIP, 1);
        // a: fees/tvl = 1/1000, b: 50/1000
        let rows = [
            hour(a, end, 1_000.0, 0.0, 1.0, 0, 0),
            hour(b, end, 1_000.0, 0.0, 50.0, 0, 0),
        ];
        let mut out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        sort_pool_snapshots(&mut out, PoolSortBy::FeesTvl);
        assert_eq!(out[0].key.address, b.address);
    }

    #[test]
    fn default_sort_remains_apr_not_net_edge() {
        assert_eq!(PoolSortBy::default(), PoolSortBy::Apr);
    }

    #[test]
    fn net_edge_rate_stage_four_formula() {
        // (100 + (-20)) / 1000 = 0.08
        assert!((compute_net_edge_rate(100.0, 1_000.0, Some(-20.0)).unwrap() - 0.08).abs() < 1e-12);
        // Negative markout lowers rate vs fees-only fees/tvl = 0.1
        let with_adverse = compute_net_edge_rate(100.0, 1_000.0, Some(-50.0)).unwrap();
        let fees_only = 100.0 / 1_000.0;
        assert!(with_adverse < fees_only);
        // Positive markout raises rate
        let with_favorable = compute_net_edge_rate(100.0, 1_000.0, Some(50.0)).unwrap();
        assert!(with_favorable > fees_only);
        // Exact offset → Some(0.0), not None
        assert_eq!(
            compute_net_edge_rate(100.0, 1_000.0, Some(-100.0)),
            Some(0.0)
        );
        // Missing markout / non-positive TVL
        assert!(compute_net_edge_rate(100.0, 1_000.0, None).is_none());
        assert!(compute_net_edge_rate(100.0, 0.0, Some(1.0)).is_none());
        assert!(compute_net_edge_rate(100.0, -1.0, Some(1.0)).is_none());
        assert!(compute_net_edge_rate(f64::NAN, 1_000.0, Some(1.0)).is_none());
    }

    #[test]
    fn attach_net_edge_requires_30m_not_only_5m() {
        use crate::screening::types::{FlowCompositionMetrics, HorizonMarkout};

        let (start, end) = window_bounds(TIP, 1);
        let key = pool_key(address!("0x00000000000000000000000000000000000000aa"));
        let mut out =
            aggregate_pool_hours(&[hour(key, end, 1_000.0, 0.0, 100.0, 0, 0)], start, end, 1)
                .expect("agg");
        let m = &mut out[0].metrics;
        m.composition = Some(FlowCompositionMetrics {
            markout_5m: Some(HorizonMarkout {
                pnl_usd: 1.0,
                ticks_avg: 1.0,
                scored_swaps: 1,
            }),
            markout_30m: None,
            markout_60m: None,
            flow_imbalance: None,
            distinct_origin_count: None,
            swaps_per_origin: None,
            top_origin_volume_share: None,
            markout_pnl_usd_by_hour_utc: [None; 24],
        });
        attach_net_edge_rate(m);
        assert!(m.net_edge_rate.is_none());

        m.composition.as_mut().unwrap().markout_30m = Some(HorizonMarkout {
            pnl_usd: -10.0,
            ticks_avg: -1.0,
            scored_swaps: 2,
        });
        attach_net_edge_rate(m);
        assert!((m.net_edge_rate.unwrap() - (100.0 + (-10.0)) / 1_000.0).abs() < 1e-12);
    }

    #[test]
    fn sort_by_net_edge_defined_before_none_then_fees_then_key() {
        let low_key = pool_key(address!("0x0000000000000000000000000000000000000001"));
        let high_key = pool_key(address!("0x0000000000000000000000000000000000000002"));
        let none_key = pool_key(address!("0x0000000000000000000000000000000000000003"));
        // Equal net edge, unequal fees → higher fees first (fees secondary).
        let fees_hi = pool_key(address!("0x0000000000000000000000000000000000000004"));
        let fees_lo = pool_key(address!("0x0000000000000000000000000000000000000005"));
        // Equal net edge, equal fees → PoolKey only.
        let key_a = pool_key(address!("0x0000000000000000000000000000000000000006"));
        let key_b = pool_key(address!("0x0000000000000000000000000000000000000007"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [
            hour(low_key, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(high_key, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(none_key, end, 1_000.0, 0.0, 99.0, 0, 0),
            hour(fees_lo, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(fees_hi, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(key_b, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(key_a, end, 1_000.0, 0.0, 10.0, 0, 0),
        ];
        let mut out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        for s in &mut out {
            let (rate, fees) = if s.key.address == high_key.address {
                (Some(0.05), 10.0)
            } else if s.key.address == low_key.address {
                (Some(0.01), 10.0)
            } else if s.key.address == none_key.address {
                (None, 99.0)
            } else if s.key.address == fees_hi.address {
                (Some(0.02), 80.0)
            } else if s.key.address == fees_lo.address {
                (Some(0.02), 20.0)
            } else {
                // key_a / key_b
                (Some(0.02), 50.0)
            };
            s.metrics.net_edge_rate = rate;
            s.metrics.fees_usd = fees;
        }
        sort_pool_snapshots(&mut out, PoolSortBy::NetEdge);
        assert_eq!(out[0].key.address, high_key.address);
        // Equal net-edge 0.02: fees_hi (80) before fees_lo (20), then key_a before key_b
        assert_eq!(out[1].key.address, fees_hi.address);
        assert_eq!(out[2].key.address, key_a.address);
        assert_eq!(out[3].key.address, key_b.address);
        assert_eq!(out[4].key.address, fees_lo.address);
        assert_eq!(out[5].key.address, low_key.address);
        assert_eq!(out[6].key.address, none_key.address);
        assert!(out[6].metrics.net_edge_rate.is_none());
    }

    #[test]
    fn sort_tie_breaks_by_chain_when_addresses_match() {
        let addr = address!("0x00000000000000000000000000000000000000ab");
        let eth = pool_key_on(ChainName::Ethereum, addr);
        let base = pool_key_on(ChainName::Base, addr);
        let (start, end) = window_bounds(TIP, 1);
        // Identical fees/tvl → identical APR; order by PoolKey (Base before Ethereum).
        let rows = [
            hour(eth, end, 1_000.0, 0.0, 10.0, 0, 0),
            hour(base, end, 1_000.0, 0.0, 10.0, 0, 0),
        ];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        assert_eq!(out[0].key.chain, ChainName::Base);
        assert_eq!(out[1].key.chain, ChainName::Ethereum);
    }

    #[test]
    fn rejects_zero_lookback() {
        let key = pool_key(address!("0x0000000000000000000000000000000000000011"));
        let rows = [hour(key, 0, 1.0, 0.0, 0.0, 0, 0)];
        assert!(aggregate_pool_hours(&rows, 0, 0, 0).is_err());
    }

    #[test]
    fn rejects_lookback_mismatch_with_window() {
        // Single hour window but lookback claims 24 hours.
        let err = aggregate_pool_hours(&[], 0, 0, 24).expect_err("mismatch");
        assert!(format!("{err:#}").contains("hourly buckets"));
    }

    #[test]
    fn rejects_row_outside_window() {
        let key = pool_key(address!("0x0000000000000000000000000000000000000033"));
        let (start, end) = window_bounds(TIP, 2);
        let outside = end + SECONDS_PER_HOUR;
        let rows = [hour(key, outside, 1_000.0, 1.0, 1.0, 1, 0)];
        let err = aggregate_pool_hours(&rows, start, end, 2).expect_err("outside");
        assert!(format!("{err:#}").contains("outside window"));
    }

    #[test]
    fn non_finite_volume_tvl_ratio_errors() {
        let err = volume_tvl_ratio(f64::MAX, f64::MIN_POSITIVE).expect_err("overflow");
        assert!(format!("{err:#}").contains("not finite"));
    }

    #[test]
    fn very_small_and_large_finite_values() {
        let key = pool_key(address!("0x0000000000000000000000000000000000000022"));
        let (start, end) = window_bounds(TIP, 1);
        let rows = [hour(key, end, 1e12, 1e-8, 1e-8, 1, 0)];
        let out = aggregate_pool_hours(&rows, start, end, 1).expect("agg");
        assert!(out[0].metrics.volume_tvl_ratio.unwrap().is_finite());
        assert!(out[0].metrics.gross_fee_apr_percent.unwrap().is_finite());
    }
}
