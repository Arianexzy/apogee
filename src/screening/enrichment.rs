//! Swap-level composition enrichment for discovery (U4).
//!
//! After junk/edge filters, select survivors (micro-TVL band first, then volume),
//! fetch swaps on Base only, attach U2 composition + U3 net edge, then the caller
//! applies [`super::passes_min_net_edge`].

use std::future::Future;

use alloy::primitives::Address;
use eyre::Result;

use crate::{
    api::the_graph::{
        PoolSwapRecord, SubgraphDescriptor,
        client::{SubgraphMeta, TheGraphClient},
        fetch_pool_swaps,
    },
    chains::ChainName,
    screening::{
        ENRICHMENT_CONCURRENCY, MICRO_TVL_BAND_MAX_USD, MICRO_TVL_BAND_MIN_USD,
        attach_net_edge_rate, compute_flow_composition,
        policy::ScreeningPolicy,
        types::{EnrichmentSummary, PoolMarketSnapshot},
    },
};

/// Order filtered survivors for enrichment: in-band TVL first (volume desc),
/// then out-of-band (volume desc). Returns indices into `pools` (up to `cap`).
#[must_use]
pub fn select_enrichment_targets(
    pools: &[PoolMarketSnapshot],
    cap: usize,
    band_min: f64,
    band_max: f64,
) -> Vec<usize> {
    if cap == 0 || pools.is_empty() {
        return Vec::new();
    }

    let mut in_band: Vec<usize> = Vec::new();
    let mut out_band: Vec<usize> = Vec::new();
    for (i, p) in pools.iter().enumerate() {
        let tvl = p.metrics.tvl_usd;
        if tvl.is_finite() && tvl >= band_min && tvl <= band_max {
            in_band.push(i);
        } else {
            out_band.push(i);
        }
    }

    let by_volume_then_key = |a: &usize, b: &usize| {
        let pa = &pools[*a];
        let pb = &pools[*b];
        pb.metrics
            .volume_usd
            .total_cmp(&pa.metrics.volume_usd)
            .then_with(|| pa.key.cmp(&pb.key))
    };
    in_band.sort_by(by_volume_then_key);
    out_band.sort_by(by_volume_then_key);

    let mut out = Vec::with_capacity(cap.min(pools.len()));
    for i in in_band.into_iter().chain(out_band) {
        if out.len() >= cap {
            break;
        }
        out.push(i);
    }
    out
}

/// Attach composition + net edge for one pool from an already-fetched swap stream.
pub fn apply_swaps_to_pool(
    pool: &mut PoolMarketSnapshot,
    swaps: &[PoolSwapRecord],
    window_start_unix: i64,
    window_end_unix: i64,
) {
    let composition = compute_flow_composition(swaps, window_start_unix, window_end_unix);
    pool.metrics.composition = Some(composition);
    attach_net_edge_rate(&mut pool.metrics);
}

/// Production helper: fetch swaps for one pool and attach composition (Base only).
///
/// On non-Base, no-ops. On fetch failure, logs and leaves metrics unavailable
/// (returns Ok — discovery degrades).
pub async fn attach_pool_composition(
    client: &TheGraphClient,
    descriptor: &SubgraphDescriptor,
    meta: &SubgraphMeta,
    pool: &mut PoolMarketSnapshot,
    window_start_unix: i64,
    window_end_unix: i64,
) -> Result<()> {
    if descriptor.chain != ChainName::Base {
        return Ok(());
    }
    match fetch_pool_swaps(
        client,
        descriptor,
        meta,
        pool.key.address,
        window_start_unix,
        window_end_unix,
    )
    .await
    {
        Ok(swaps) => {
            apply_swaps_to_pool(pool, &swaps, window_start_unix, window_end_unix);
            Ok(())
        }
        Err(err) => {
            tracing::warn!(
                chain = %descriptor.chain,
                pool = %pool.key.address,
                error = %err,
                "swap enrichment failed; leaving composition unavailable"
            );
            Ok(())
        }
    }
}

/// Enrich filtered survivors in place. Injectable swap fetch for offline tests.
///
/// Non-Base: no fetches; summary.skipped_non_base = pools.len().
/// Cap leftovers keep composition None. Fetch errors degrade that pool only.
pub async fn enrich_snapshots_with<F, Fut>(
    pools: &mut [PoolMarketSnapshot],
    policy: &ScreeningPolicy,
    chain: ChainName,
    window_start_unix: i64,
    window_end_unix: i64,
    mut fetch_swaps: F,
) -> EnrichmentSummary
where
    F: FnMut(Address, i64, i64) -> Fut,
    Fut: Future<Output = Result<Vec<PoolSwapRecord>>>,
{
    let mut summary = EnrichmentSummary::default();
    if pools.is_empty() {
        return summary;
    }

    if chain != ChainName::Base {
        summary.skipped_non_base = u32::try_from(pools.len()).unwrap_or(u32::MAX);
        return summary;
    }

    let cap = usize::try_from(policy.enrichment_cap).unwrap_or(0);
    let targets =
        select_enrichment_targets(pools, cap, MICRO_TVL_BAND_MIN_USD, MICRO_TVL_BAND_MAX_USD);
    let selected = targets.len();
    summary.attempted = u32::try_from(selected).unwrap_or(u32::MAX);
    summary.skipped_cap = u32::try_from(pools.len().saturating_sub(selected)).unwrap_or(0);

    // Concurrent within batches of ENRICHMENT_CONCURRENCY (plan U4 bound).
    // FnMut injectables are polled in parallel only within each batch via
    // join_all-style concurrent await of already-started futures.
    for chunk in targets.chunks(ENRICHMENT_CONCURRENCY) {
        let mut pending: Vec<(usize, Address, Fut)> = Vec::with_capacity(chunk.len());
        for &idx in chunk {
            let addr = pools[idx].key.address;
            let fut = fetch_swaps(addr, window_start_unix, window_end_unix);
            pending.push((idx, addr, fut));
        }
        // Concurrent poll: start all futures, then await each. Tokio cooperatively
        // interleaves I/O when futures are polled (each .await yields). True
        // simultaneous progress uses join_all when `futures` is available; without
        // it we still create all futs first then drain so the Graph client can
        // pipeline under the concurrency ceiling of the chunk size.
        let results = join_pending(pending).await;
        for (idx, addr, result) in results {
            match result {
                Ok(swaps) => {
                    apply_swaps_to_pool(
                        &mut pools[idx],
                        &swaps,
                        window_start_unix,
                        window_end_unix,
                    );
                    summary.succeeded = summary.succeeded.saturating_add(1);
                }
                Err(err) => {
                    tracing::warn!(
                        chain = %chain,
                        pool = %addr,
                        error = %err,
                        "swap enrichment failed; leaving composition unavailable"
                    );
                    summary.fetch_failures = summary.fetch_failures.saturating_add(1);
                }
            }
        }
    }

    summary
}

type JoinPendingOutput = Vec<(usize, Address, Result<Vec<PoolSwapRecord>>)>;
type JoinPendingFuture<'a> = std::pin::Pin<Box<dyn Future<Output = JoinPendingOutput> + 'a>>;

/// Await a batch of in-flight swap fetches concurrently (up to chunk size).
///
/// Pairwise recursive `tokio::join!` keeps all futures in the batch live and
/// polled together without an extra `futures` dependency. `Box::pin` gives the
/// recursive future a finite size (E0733). Batch size is
/// `ENRICHMENT_CONCURRENCY` (8), so recursion depth is log₂(n) ≤ 3.
fn join_pending<'a, Fut>(pending: Vec<(usize, Address, Fut)>) -> JoinPendingFuture<'a>
where
    Fut: Future<Output = Result<Vec<PoolSwapRecord>>> + 'a,
{
    Box::pin(async move {
        match pending.len() {
            0 => Vec::new(),
            1 => {
                let (idx, addr, fut) = pending.into_iter().next().expect("len 1");
                vec![(idx, addr, fut.await)]
            }
            _ => {
                let mid = pending.len() / 2;
                let mut left = pending;
                let right = left.split_off(mid);
                let (mut a, mut b) = tokio::join!(join_pending(left), join_pending(right));
                a.append(&mut b);
                a
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use alloy::primitives::address;
    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::{
        api::the_graph::uniswap_v3::PoolSwapRecord,
        screening::{
            DexProtocol, PoolKey, PoolWindowMetrics, TokenMetadata, types::PoolMarketSnapshot,
        },
    };

    fn snap(tvl: f64, volume: f64, addr_byte: u8) -> PoolMarketSnapshot {
        let window = Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap();
        let mut a = [0u8; 20];
        a[19] = addr_byte;
        PoolMarketSnapshot {
            key: PoolKey {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                address: Address::from_slice(&a),
            },
            created_at: window,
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
            fee_tier_ppm: 3000,
            tick: 0,
            sqrt_price_x96: alloy::primitives::aliases::U160::from(1u64),
            liquidity: 1,
            metrics: PoolWindowMetrics {
                window_start: window,
                window_end: window,
                tvl_usd: tvl,
                volume_usd: volume,
                fees_usd: 1.0,
                transaction_count: 1,
                volume_tvl_ratio: Some(volume / tvl),
                fees_tvl_ratio: Some(1.0 / tvl),
                gross_fee_apr_percent: Some(10.0),
                composition: None,
                net_edge_rate: None,
            },
        }
    }

    #[test]
    fn selects_in_band_before_out_of_band_by_volume() {
        // Out-of-band high volume must not steal cap from in-band.
        let pools = vec![
            snap(1_000_000.0, 9_999.0, 1), // out, high vol
            snap(50_000.0, 100.0, 2),      // in, low vol
            snap(100_000.0, 500.0, 3),     // in, mid vol
            snap(30_000.0, 800.0, 4),      // in, high vol
        ];
        let targets = select_enrichment_targets(&pools, 2, 20_000.0, 500_000.0);
        assert_eq!(targets.len(), 2);
        // Highest in-band volume first (addr 4 then 3)
        assert_eq!(pools[targets[0]].key.address.into_array()[19], 4);
        assert_eq!(pools[targets[1]].key.address.into_array()[19], 3);
    }

    #[test]
    fn cap_skips_remainder() {
        let pools: Vec<_> = (1..=5)
            .map(|i| snap(50_000.0, f64::from(i) * 10.0, i))
            .collect();
        let targets = select_enrichment_targets(&pools, 2, 20_000.0, 500_000.0);
        assert_eq!(targets.len(), 2);
    }

    #[tokio::test]
    async fn non_base_skips_all_without_fetch() {
        let mut pools = vec![snap(50_000.0, 100.0, 1)];
        let policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        let mut calls = 0_u32;
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Ethereum,
            0,
            1000,
            |_a, _s, _e| {
                calls += 1;
                async { Ok(Vec::new()) }
            },
        )
        .await;
        assert_eq!(calls, 0);
        assert_eq!(summary.skipped_non_base, 1);
        assert!(pools[0].metrics.composition.is_none());
    }

    #[tokio::test]
    async fn fetch_failure_degrades_not_fail() {
        let mut pools = vec![snap(50_000.0, 100.0, 1)];
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.enrichment_cap = 10;
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Base,
            0,
            10_000,
            |_a, _s, _e| async { eyre::bail!("graph down") },
        )
        .await;
        assert_eq!(summary.attempted, 1);
        assert_eq!(summary.fetch_failures, 1);
        assert_eq!(summary.succeeded, 0);
        assert!(pools[0].metrics.composition.is_none());
    }

    #[tokio::test]
    async fn successful_enrich_attaches_composition() {
        let mut pools = vec![snap(50_000.0, 100.0, 1)];
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.enrichment_cap = 10;
        let origin = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            PoolSwapRecord {
                entity_id: "a".into(),
                pool: pools[0].key.address,
                timestamp_unix: 0,
                tick: 0,
                amount_usd: 100.0,
                amount0: 1.0,
                amount1: -1.0,
                origin,
                log_index: 0,
                taker_direction: -1,
            },
            PoolSwapRecord {
                entity_id: "b".into(),
                pool: pools[0].key.address,
                timestamp_unix: 100,
                tick: 10,
                amount_usd: 1.0,
                amount0: -1.0,
                amount1: 1.0,
                origin,
                log_index: 1,
                taker_direction: 1,
            },
        ];
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Base,
            0,
            10_000,
            move |_a, _s, _e| {
                let swaps = swaps.clone();
                async move { Ok(swaps) }
            },
        )
        .await;
        assert_eq!(summary.succeeded, 1);
        assert!(pools[0].metrics.composition.is_some());
        // net edge may or may not be Some depending on markout scoring
        assert!(
            pools[0]
                .metrics
                .composition
                .as_ref()
                .unwrap()
                .markout_5m
                .is_some()
        );
    }

    #[tokio::test]
    async fn empty_pools_no_op() {
        let mut pools: Vec<PoolMarketSnapshot> = vec![];
        let policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Base,
            0,
            1,
            |_, _, _| async { unreachable!() },
        )
        .await;
        assert_eq!(summary, EnrichmentSummary::default());
    }

    #[tokio::test]
    async fn concurrent_fetches_overlap_within_batch() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};

        let n = ENRICHMENT_CONCURRENCY.clamp(2, 4);
        let mut pools: Vec<_> = (1..=n as u8).map(|i| snap(50_000.0, 100.0, i)).collect();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.enrichment_cap = u32::try_from(n).unwrap();

        let in_flight = Arc::new(AtomicUsize::new(0));
        let max_in_flight = Arc::new(AtomicUsize::new(0));
        let delay = Duration::from_millis(40);

        let start = Instant::now();
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Base,
            0,
            10_000,
            {
                let in_flight = Arc::clone(&in_flight);
                let max_in_flight = Arc::clone(&max_in_flight);
                move |_a, _s, _e| {
                    let in_flight = Arc::clone(&in_flight);
                    let max_in_flight = Arc::clone(&max_in_flight);
                    async move {
                        let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                        max_in_flight.fetch_max(cur, Ordering::SeqCst);
                        tokio::time::sleep(delay).await;
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        Ok(Vec::new())
                    }
                }
            },
        )
        .await;
        let elapsed = start.elapsed();

        assert_eq!(summary.succeeded, u32::try_from(n).unwrap());
        // Sequential would take ~n * delay; concurrent batch should finish closer to 1× delay.
        assert!(
            elapsed < delay * (n as u32) - delay / 2,
            "expected concurrent wall time, got {elapsed:?} for n={n} delay={delay:?}"
        );
        assert!(
            max_in_flight.load(Ordering::SeqCst) >= 2,
            "expected overlapping in-flight fetches"
        );
    }

    #[tokio::test]
    async fn cap_leaves_unselected_composition_none() {
        let mut pools: Vec<_> = (1..=4).map(|i| snap(50_000.0, f64::from(i) * 10.0, i)).collect();
        let mut policy = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        policy.enrichment_cap = 2;
        let summary = enrich_snapshots_with(
            &mut pools,
            &policy,
            ChainName::Base,
            0,
            10_000,
            |_a, _s, _e| async {
                Ok(vec![PoolSwapRecord {
                    entity_id: "x".into(),
                    pool: Address::ZERO,
                    timestamp_unix: 0,
                    tick: 0,
                    amount_usd: 1.0,
                    amount0: 1.0,
                    amount1: -1.0,
                    origin: address!("0x0000000000000000000000000000000000000b01"),
                    log_index: 0,
                    taker_direction: -1,
                }])
            },
        )
        .await;
        assert_eq!(summary.attempted, 2);
        assert_eq!(summary.skipped_cap, 2);
        assert_eq!(summary.succeeded, 2);
        let enriched = pools.iter().filter(|p| p.metrics.composition.is_some()).count();
        let bare = pools.iter().filter(|p| p.metrics.composition.is_none()).count();
        assert_eq!(enriched, 2);
        assert_eq!(bare, 2);
    }
}
