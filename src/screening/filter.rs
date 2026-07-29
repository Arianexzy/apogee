//! Pure policy application on market snapshots.

use chrono::{DateTime, Utc};

use crate::screening::{
    policy::ScreeningPolicy,
    types::{PoolMarketSnapshot, PoolWindowMetrics},
};

/// Keep only snapshots that pass hard screening gates.
///
/// Always drops non-positive TVL and non-finite ranking metrics. Order of the
/// input is not preserved meaningfully; callers should re-sort after filter.
#[must_use]
pub fn filter_snapshots(
    policy: &ScreeningPolicy,
    snapshots: &[PoolMarketSnapshot],
    indexed_at: DateTime<Utc>,
) -> Vec<PoolMarketSnapshot> {
    snapshots
        .iter()
        .filter(|snap| passes_policy(policy, snap, indexed_at))
        .cloned()
        .collect()
}

fn passes_policy(
    policy: &ScreeningPolicy,
    snap: &PoolMarketSnapshot,
    indexed_at: DateTime<Utc>,
) -> bool {
    let m = &snap.metrics;

    if !m.tvl_usd.is_finite() || m.tvl_usd <= 0.0 {
        return false;
    }
    if !m.volume_usd.is_finite() || !m.fees_usd.is_finite() {
        return false;
    }
    if let Some(apr) = m.gross_fee_apr_percent
        && !apr.is_finite()
    {
        return false;
    }
    if let Some(ratio) = m.volume_tvl_ratio
        && !ratio.is_finite()
    {
        return false;
    }

    if m.tvl_usd < policy.min_tvl_usd {
        return false;
    }
    if let Some(max_tvl) = policy.max_tvl_usd
        && m.tvl_usd > max_tvl
    {
        return false;
    }
    if m.volume_usd < policy.min_volume_usd {
        return false;
    }
    if m.transaction_count < policy.min_transaction_count {
        return false;
    }

    let age_hours = pair_age_hours(snap.created_at, indexed_at);
    if age_hours < policy.min_pair_age_hours {
        return false;
    }

    if let Some(min_ratio) = policy.min_volume_tvl_ratio {
        match m.volume_tvl_ratio {
            Some(ratio) if ratio >= min_ratio => {}
            _ => return false,
        }
    }

    if let Some(min_apr) = policy.min_gross_fee_apr_percent {
        match m.gross_fee_apr_percent {
            Some(apr) if apr >= min_apr => {}
            _ => return false,
        }
    }

    if let Some(min_fees_tvl) = policy.min_fees_tvl_ratio {
        match m.fees_tvl_ratio {
            Some(ratio) if ratio >= min_fees_tvl => {}
            _ => return false,
        }
    }

    if let Some(ratio) = m.fees_tvl_ratio
        && !ratio.is_finite()
    {
        return false;
    }

    // Note: `min_net_edge_rate` is **not** applied here. Composition/net edge
    // exist only after swap enrichment (U4). Use [`passes_min_net_edge`] then.

    true
}

/// Post-enrichment net-edge floor. Call after enrichment attempts attach rates.
///
/// - `min == None` → always passes (no floor).
/// - `min == Some(floor)` → **only** finite attached rates are gated (`rate >= floor`).
///   Missing `net_edge_rate` (**None**) **passes** so unenriched pools (cap leftovers,
///   non-Base, fetch failure, unscorable 30m) are not wiped — plan U4 acceptance.
///   Finite rates below the floor fail; non-finite `Some` fails.
#[must_use]
pub fn passes_min_net_edge(metrics: &PoolWindowMetrics, min: Option<f64>) -> bool {
    match min {
        None => true,
        Some(floor) => match metrics.net_edge_rate {
            None => true,
            Some(rate) => rate.is_finite() && rate >= floor,
        },
    }
}

fn pair_age_hours(created_at: DateTime<Utc>, indexed_at: DateTime<Utc>) -> f64 {
    let secs = indexed_at.signed_duration_since(created_at).num_seconds();
    if secs <= 0 {
        return 0.0;
    }
    secs as f64 / 3_600.0
}

#[cfg(test)]
mod tests {
    use alloy::primitives::{address, aliases::U160};
    use chrono::TimeZone;

    use super::*;
    use crate::{
        chains::ChainName,
        screening::{DexProtocol, PoolKey, PoolWindowMetrics, TokenMetadata},
    };

    fn snap(
        tvl: f64,
        volume: f64,
        txs: u64,
        created: DateTime<Utc>,
        apr: Option<f64>,
    ) -> PoolMarketSnapshot {
        let window = Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap();
        PoolMarketSnapshot {
            key: PoolKey {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                address: address!("0x00000000000000000000000000000000000000bb"),
            },
            created_at: created,
            token0: TokenMetadata {
                address: address!("0x0000000000000000000000000000000000000001"),
                symbol: "A".into(),
                decimals: 18,
            },
            token1: TokenMetadata {
                address: address!("0x0000000000000000000000000000000000000002"),
                symbol: "B".into(),
                decimals: 18,
            },
            fee_tier_ppm: 3_000,
            tick: 0,
            sqrt_price_x96: U160::from(1_u64),
            liquidity: 1,
            metrics: PoolWindowMetrics {
                window_start: window,
                window_end: window,
                tvl_usd: tvl,
                volume_usd: volume,
                fees_usd: 10.0,
                transaction_count: txs,
                volume_tvl_ratio: if tvl > 0.0 { Some(volume / tvl) } else { None },
                fees_tvl_ratio: if tvl > 0.0 { Some(10.0 / tvl) } else { None },
                gross_fee_apr_percent: apr,
                composition: None,
                net_edge_rate: None,
            },
        }
    }

    #[test]
    fn keeps_pool_meeting_all_gates() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let policy = ScreeningPolicy::test_filters(1_000.0, 100.0, 24.0, 5, None);
        let out = filter_snapshots(
            &policy,
            &[snap(2_000.0, 200.0, 10, created, Some(10.0))],
            indexed,
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn drops_below_min_tvl_even_with_high_apr() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let policy = ScreeningPolicy::test_filters(50_000.0, 0.0, 0.0, 0, None);
        let junk = snap(100.0, 1_000.0, 100, created, Some(1_000.0));
        let good = snap(60_000.0, 1_000.0, 100, created, Some(5.0));
        let out = filter_snapshots(&policy, &[junk, good], indexed);
        assert_eq!(out.len(), 1);
        assert!(out[0].metrics.tvl_usd >= 50_000.0);
    }

    #[test]
    fn tvl_exactly_at_min_kept() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let policy = ScreeningPolicy::test_filters(1_000.0, 0.0, 0.0, 0, None);
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(1_000.0, 0.0, 0, created, Some(1.0))],
                indexed
            )
            .len(),
            1
        );
        assert_eq!(
            filter_snapshots(&policy, &[snap(999.0, 0.0, 0, created, Some(1.0))], indexed).len(),
            0
        );
    }

    #[test]
    fn always_drops_non_positive_tvl() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        assert!(
            filter_snapshots(&policy, &[snap(0.0, 100.0, 10, created, None)], indexed).is_empty()
        );
        assert!(
            filter_snapshots(&policy, &[snap(-5.0, 100.0, 10, created, None)], indexed).is_empty()
        );
    }

    #[test]
    fn pair_age_exactly_at_min_kept() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(); // 24h
        let policy = ScreeningPolicy::test_filters(1.0, 0.0, 24.0, 0, None);
        assert_eq!(
            filter_snapshots(&policy, &[snap(10.0, 0.0, 0, created, Some(1.0))], indexed).len(),
            1
        );
        let young = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        assert_eq!(
            filter_snapshots(&policy, &[snap(10.0, 0.0, 0, young, Some(1.0))], indexed).len(),
            0
        );
    }

    #[test]
    fn optional_volume_tvl_ratio_gate() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let policy = ScreeningPolicy::test_filters(100.0, 0.0, 0.0, 0, Some(0.5));
        // volume/tvl = 0.2
        assert!(
            filter_snapshots(
                &policy,
                &[snap(100.0, 20.0, 0, created, Some(1.0))],
                indexed
            )
            .is_empty()
        );
        // volume/tvl = 0.5
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(100.0, 50.0, 0, created, Some(1.0))],
                indexed
            )
            .len(),
            1
        );
    }

    #[test]
    fn drops_above_max_tvl() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.max_tvl_usd = Some(1_000_000.0);
        assert!(
            filter_snapshots(
                &policy,
                &[snap(5_000_000.0, 100.0, 10, created, Some(100.0))],
                indexed
            )
            .is_empty()
        );
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(500_000.0, 100.0, 10, created, Some(100.0))],
                indexed
            )
            .len(),
            1
        );
    }

    #[test]
    fn passes_min_net_edge_helper_post_enrichment_only() {
        let mut m = snap(100.0, 10.0, 1, Utc::now(), Some(1.0)).metrics;
        assert!(passes_min_net_edge(&m, None));
        // Missing rate: pass-through (unenriched / unscorable keep their seat).
        assert!(passes_min_net_edge(&m, Some(0.0)));
        m.net_edge_rate = Some(0.0);
        assert!(passes_min_net_edge(&m, Some(0.0)));
        assert!(!passes_min_net_edge(&m, Some(0.01)));
        m.net_edge_rate = Some(-0.05);
        assert!(!passes_min_net_edge(&m, Some(0.0)));
        m.net_edge_rate = Some(0.05);
        assert!(passes_min_net_edge(&m, Some(0.0)));
        m.net_edge_rate = Some(f64::NAN);
        assert!(!passes_min_net_edge(&m, Some(0.0)));
        // Pre-enrichment passes_policy must not use min_net_edge_rate even if set.
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.min_net_edge_rate = Some(0.0);
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(100_000.0, 100.0, 10, created, Some(50.0))],
                indexed
            )
            .len(),
            1,
            "unenriched snapshots still pass pre-filter when only min_net_edge is set"
        );
    }

    #[test]
    fn drops_below_min_gross_fee_apr() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.min_gross_fee_apr_percent = Some(50.0);
        assert!(
            filter_snapshots(
                &policy,
                &[snap(100_000.0, 100.0, 10, created, Some(5.0))],
                indexed
            )
            .is_empty()
        );
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(100_000.0, 100.0, 10, created, Some(50.0))],
                indexed
            )
            .len(),
            1
        );
        assert!(
            filter_snapshots(
                &policy,
                &[snap(100_000.0, 100.0, 10, created, None)],
                indexed
            )
            .is_empty()
        );
    }

    #[test]
    fn drops_below_min_fees_tvl_ratio() {
        let indexed = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.min_fees_tvl_ratio = Some(0.01);
        // fees_tvl in snap helper is 10/tvl → for tvl=1000 ratio=0.01
        assert_eq!(
            filter_snapshots(
                &policy,
                &[snap(1_000.0, 100.0, 10, created, Some(100.0))],
                indexed
            )
            .len(),
            1
        );
        // tvl=10_000 → fees/tvl = 0.001
        assert!(
            filter_snapshots(
                &policy,
                &[snap(10_000.0, 100.0, 10, created, Some(100.0))],
                indexed
            )
            .is_empty()
        );
    }
}
