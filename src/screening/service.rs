//! Read-only pool discovery orchestration.
//!
//! Pipeline: resolve Subgraph source → fetch `_meta` → check freshness vs RPC
//! head → fetch hourly rows → aggregate → policy filter → **swap enrich (Base)** →
//! net-edge gate → sort → optional limit → [`PoolDiscoveryReport`].
//!
//! Prefer [`discover_pools_on_chain`] at production call sites: it validates the
//! RPC chain ID and reads the head via a read-only Alloy provider before
//! discovery. [`discover_pools`] accepts a pre-resolved head for tests and
//! advanced callers.
//!
//! Multi-chain runs call single-chain discovery with no limit, then
//! [`merge_and_rank_snapshots`]. This module never constructs a wallet or
//! submits transactions. Gross fee APR remains a ranking heuristic only.

use std::future::Future;

use alloy::primitives::Address;
use alloy::providers::Provider;
use chrono::{DateTime, Utc};
use eyre::{Context, Result};

use crate::{
    api::the_graph::{
        PoolHourRecord, PoolSwapRecord, SubgraphDescriptor,
        client::{SubgraphMeta, TheGraphClient},
        fetch_pool_hours, fetch_pool_swaps, hourly_window, uniswap_v3_descriptor,
    },
    chains::{Chain, ChainName, validate_provider_chain},
    screening::{
        aggregate_pool_hours, enrich_snapshots_with, filter_snapshots, passes_min_net_edge,
        policy::ScreeningPolicy,
        sort_pool_snapshots,
        types::{PoolDiscoveryReport, PoolMarketSnapshot, SourceMetadata},
    },
};

/// Stable provenance label for The Graph as an index provider.
const SOURCE_PROVIDER: &str = "the_graph";

/// Parameters for a single-chain discovery run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryRequest {
    /// Chain whose Uniswap V3 Subgraph to query.
    pub chain: ChainName,
    /// Indexed hourly lookback length (must be ≥ 1).
    pub lookback_hours: u32,
    /// Maximum pools after ranking. `None` returns all policy survivors (multi-chain).
    pub limit: Option<usize>,
    /// Ranking metric (highest first).
    pub sort_by: crate::screening::PoolSortBy,
}

/// Discover pools after validating the RPC endpoint and reading its head block.
///
/// # Errors
///
/// Chain name mismatch, RPC chain-ID mismatch, RPC head query failure, or any
/// error from [`discover_pools`].
pub async fn discover_pools_on_chain<C, P>(
    request: DiscoveryRequest,
    policy: &ScreeningPolicy,
    chain: &C,
    provider: &P,
    client: &TheGraphClient,
) -> Result<PoolDiscoveryReport>
where
    C: Chain,
    P: Provider<C::Network>,
{
    let rpc_head_block = resolve_rpc_head(request.chain, chain, provider).await?;
    discover_pools(request, policy, rpc_head_block, client).await
}

/// Validate RPC chain ID and return the current head block.
///
/// # Errors
///
/// Request chain does not match the provider chain's metadata name, RPC chain
/// ID mismatch, or head-block query failure.
pub async fn resolve_rpc_head<C, P>(
    request_chain: ChainName,
    chain: &C,
    provider: &P,
) -> Result<u64>
where
    C: Chain,
    P: Provider<C::Network>,
{
    let metadata_name = chain.metadata().name;
    if request_chain != metadata_name {
        eyre::bail!(
            "discovery request chain {request_chain} does not match provider chain {metadata_name}"
        );
    }
    validate_provider_chain(chain, provider).await?;
    provider
        .get_block_number()
        .await
        .wrap_err("failed to query RPC head block")
}

/// Discover and rank Uniswap V3 pools for `request` with a pre-resolved RPC head.
///
/// Prefer [`discover_pools_on_chain`] unless the head is already validated.
///
/// # Errors
///
/// Missing screener source, Graph failures, freshness violations,
/// fetch/aggregation errors, or invalid request fields.
pub async fn discover_pools(
    request: DiscoveryRequest,
    policy: &ScreeningPolicy,
    rpc_head_block: u64,
    client: &TheGraphClient,
) -> Result<PoolDiscoveryReport> {
    discover_pools_with(
        request,
        policy,
        rpc_head_block,
        |subgraph_id| {
            let subgraph_id = subgraph_id.to_string();
            async move { client.subgraph_meta(&subgraph_id).await }
        },
        |descriptor, meta, lookback| {
            let descriptor = descriptor.clone();
            let meta = meta.clone();
            async move { fetch_pool_hours(client, &descriptor, &meta, lookback).await }
        },
        |descriptor, meta, pool, window_start, window_end| {
            let descriptor = descriptor.clone();
            let meta = meta.clone();
            async move {
                fetch_pool_swaps(client, &descriptor, &meta, pool, window_start, window_end).await
            }
        },
    )
    .await
}

/// Merge multi-chain filtered snapshots, sort, and apply a global limit.
///
/// # Errors
///
/// `limit == 0`, or empty `sources` when pools is non-empty.
pub fn merge_and_rank_snapshots(
    sources: Vec<SourceMetadata>,
    pools: Vec<PoolMarketSnapshot>,
    limit: usize,
    sort_by: crate::screening::PoolSortBy,
) -> Result<PoolDiscoveryReport> {
    merge_and_rank_snapshots_with_errors(sources, pools, limit, Vec::new(), sort_by, None)
}

/// Like [`merge_and_rank_snapshots`], attaching per-chain discovery failures and
/// optional summed [`EnrichmentSummary`] from per-chain runs.
pub fn merge_and_rank_snapshots_with_errors(
    sources: Vec<SourceMetadata>,
    mut pools: Vec<PoolMarketSnapshot>,
    limit: usize,
    errors: Vec<crate::screening::ChainDiscoveryError>,
    sort_by: crate::screening::PoolSortBy,
    enrichment: Option<crate::screening::types::EnrichmentSummary>,
) -> Result<PoolDiscoveryReport> {
    if limit == 0 {
        eyre::bail!("limit must be >= 1");
    }
    if sources.is_empty() && !pools.is_empty() {
        eyre::bail!("sources must not be empty when pools are present");
    }
    sort_pool_snapshots(&mut pools, sort_by);
    let pools = apply_discovery_limit(pools, limit)?;
    Ok(PoolDiscoveryReport {
        sources,
        pools,
        errors,
        enrichment,
    })
}

/// Full discovery pipeline with injectable Subgraph I/O (unit tests).
async fn discover_pools_with<FetchMeta, FetchHours, FetchSwaps, MetaFut, HoursFut, SwapsFut>(
    request: DiscoveryRequest,
    policy: &ScreeningPolicy,
    rpc_head_block: u64,
    mut fetch_meta: FetchMeta,
    mut fetch_hours: FetchHours,
    mut fetch_swaps: FetchSwaps,
) -> Result<PoolDiscoveryReport>
where
    FetchMeta: FnMut(&str) -> MetaFut,
    MetaFut: Future<Output = Result<SubgraphMeta>>,
    FetchHours: FnMut(&SubgraphDescriptor, &SubgraphMeta, u32) -> HoursFut,
    HoursFut: Future<Output = Result<Vec<PoolHourRecord>>>,
    FetchSwaps: FnMut(&SubgraphDescriptor, &SubgraphMeta, Address, i64, i64) -> SwapsFut,
    SwapsFut: Future<Output = Result<Vec<PoolSwapRecord>>>,
{
    validate_request(request)?;

    let descriptor = uniswap_v3_descriptor(request.chain)?;
    let meta = fetch_meta(descriptor.subgraph_id.as_str())
        .await
        .wrap_err_with(|| format!("failed to fetch Subgraph _meta for {}", request.chain))?;

    check_subgraph_freshness(
        meta.block_number,
        rpc_head_block,
        descriptor.max_index_lag_blocks,
    )
    .wrap_err_with(|| format!("Subgraph freshness check failed for {}", request.chain))?;

    let hours = fetch_hours(&descriptor, &meta, request.lookback_hours)
        .await
        .wrap_err_with(|| format!("failed to fetch poolHourDatas for {}", request.chain))?;

    // Hour-aligned bounds for poolHourDatas aggregation only.
    let (window_start, window_end_hour) =
        hourly_window(meta.block_timestamp_unix, request.lookback_hours)?;

    let pools = aggregate_pool_hours(
        &hours,
        window_start,
        window_end_hour,
        request.lookback_hours,
    )
    .wrap_err("failed to aggregate pool hours")?;

    let source = build_source_metadata(&descriptor, &meta, rpc_head_block)?;
    let mut pools = filter_snapshots(policy, &pools, source.indexed_at);

    // Swap / composition window: same start as hours, but end is the indexed tip
    // second (not the hour floor). Using the hour floor as timestamp_lte drops
    // nearly all activity in the open tip hour while fees still include that bucket.
    let swap_window_end = meta.block_timestamp_unix;

    let enrichment = enrich_snapshots_with(
        &mut pools,
        policy,
        request.chain,
        window_start,
        swap_window_end,
        |pool_addr, start, end| {
            let descriptor = &descriptor;
            let meta = &meta;
            fetch_swaps(descriptor, meta, pool_addr, start, end)
        },
    )
    .await;

    pools.retain(|p| passes_min_net_edge(&p.metrics, policy.min_net_edge_rate));
    sort_pool_snapshots(&mut pools, request.sort_by);
    let pools = match request.limit {
        Some(limit) => apply_discovery_limit(pools, limit)?,
        None => pools,
    };

    Ok(PoolDiscoveryReport {
        sources: vec![source],
        pools,
        errors: Vec::new(),
        enrichment: Some(enrichment),
    })
}

/// Compare Subgraph indexed block to RPC head.
///
/// - Errors if the Subgraph is **ahead** of the RPC (`indexed > rpc_head`).
/// - Errors if lag `rpc_head - indexed` is **greater than** `max_index_lag_blocks`.
/// - Accepts lag in `0..=max_index_lag_blocks` inclusive.
pub fn check_subgraph_freshness(
    indexed_block: u64,
    rpc_head_block: u64,
    max_index_lag_blocks: u64,
) -> Result<()> {
    if indexed_block > rpc_head_block {
        eyre::bail!("Subgraph indexed block {indexed_block} is ahead of RPC head {rpc_head_block}");
    }
    let lag = rpc_head_block - indexed_block;
    if lag > max_index_lag_blocks {
        eyre::bail!(
            "Subgraph lag {lag} blocks exceeds maximum {max_index_lag_blocks} \
             (indexed {indexed_block}, RPC head {rpc_head_block})"
        );
    }
    Ok(())
}

fn validate_request(request: DiscoveryRequest) -> Result<()> {
    if request.lookback_hours == 0 {
        eyre::bail!("lookback_hours must be >= 1");
    }
    if let Some(0) = request.limit {
        eyre::bail!("limit must be >= 1");
    }
    Ok(())
}

/// Keep the first `limit` pools from an already-sorted list.
fn apply_discovery_limit(
    mut pools: Vec<PoolMarketSnapshot>,
    limit: usize,
) -> Result<Vec<PoolMarketSnapshot>> {
    if limit == 0 {
        eyre::bail!("limit must be >= 1");
    }
    if pools.len() > limit {
        pools.truncate(limit);
    }
    Ok(pools)
}

fn build_source_metadata(
    descriptor: &SubgraphDescriptor,
    meta: &SubgraphMeta,
    rpc_head_block: u64,
) -> Result<SourceMetadata> {
    let indexed_at =
        DateTime::<Utc>::from_timestamp(meta.block_timestamp_unix, 0).ok_or_else(|| {
            eyre::eyre!(
                "indexed timestamp out of range: {}",
                meta.block_timestamp_unix
            )
        })?;
    Ok(SourceMetadata {
        chain: descriptor.chain,
        provider: SOURCE_PROVIDER.to_string(),
        subgraph_id: descriptor.subgraph_id.clone(),
        deployment: meta.deployment.clone(),
        indexed_block: meta.block_number,
        indexed_at,
        rpc_head_block,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use alloy::{
        network::Ethereum,
        primitives::{Address, address, aliases::U160},
        providers::{Provider, ProviderBuilder},
        transports::mock::Asserter,
    };
    use chrono::TimeZone;
    use reqwest::Url;

    use super::*;
    use crate::{
        api::the_graph::DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID,
        chains::{ChainMetadata, ReceiptPolicy},
        config::app::Signer,
        screening::{DexProtocol, PoolKey, ScreeningPolicy, TokenMetadata, aggregate_pool_hours},
    };

    const TIP: i64 = 1_699_999_200;
    const MAX_LAG: u64 = 300;

    fn sample_meta(indexed_block: u64) -> SubgraphMeta {
        SubgraphMeta {
            block_number: indexed_block,
            block_hash: "0xabc".into(),
            block_timestamp_unix: TIP,
            deployment: "QmDeploy".into(),
            has_indexing_errors: false,
        }
    }

    fn sample_hour(key: PoolKey, fees: f64) -> PoolHourRecord {
        PoolHourRecord {
            key,
            entity_id: format!("{}-{TIP}", key.address),
            period_start_unix: TIP,
            created_at_unix: TIP,
            token0: TokenMetadata {
                address: address!("0x00000000000000000000000000000000000000a1"),
                symbol: "A".into(),
                decimals: 18,
            },
            token1: TokenMetadata {
                address: address!("0x00000000000000000000000000000000000000b1"),
                symbol: "B".into(),
                decimals: 18,
            },
            fee_tier_ppm: 3_000,
            tick: 0,
            sqrt_price_x96: U160::from(1_u64),
            liquidity: 1,
            tvl_usd: 1_000.0,
            volume_usd: 0.0,
            fees_usd: fees,
            transaction_count: 0,
        }
    }

    #[test]
    fn freshness_accepts_equal_heads() {
        check_subgraph_freshness(100, 100, 300).expect("equal");
    }

    #[test]
    fn freshness_accepts_lag_within_limit() {
        check_subgraph_freshness(100, 250, 300).expect("within");
    }

    #[test]
    fn freshness_accepts_lag_exactly_at_limit() {
        check_subgraph_freshness(100, 400, 300).expect("at limit");
    }

    #[test]
    fn freshness_rejects_lag_above_limit() {
        let err = check_subgraph_freshness(100, 401, 300).expect_err("over limit");
        assert!(format!("{err:#}").contains("exceeds maximum"));
    }

    #[test]
    fn freshness_rejects_subgraph_ahead_of_rpc() {
        let err = check_subgraph_freshness(200, 100, 300).expect_err("ahead");
        assert!(format!("{err:#}").contains("ahead of RPC"));
    }

    fn loose_policy() -> ScreeningPolicy {
        ScreeningPolicy {
            chains: vec![ChainName::Base],
            lookback_hours: 24,
            limit: 50,
            min_tvl_usd: 0.0,
            min_volume_usd: 0.0,
            min_pair_age_hours: 0.0,
            min_transaction_count: 0,
            min_volume_tvl_ratio: None,
            max_tvl_usd: None,
            min_gross_fee_apr_percent: None,
            min_fees_tvl_ratio: None,
            min_net_edge_rate: None,
            enrichment_cap: 50,
        }
    }

    #[test]
    fn rejects_zero_lookback_and_limit() {
        assert!(
            validate_request(DiscoveryRequest {
                chain: ChainName::Base,
                lookback_hours: 0,
                limit: Some(10),
                sort_by: crate::screening::PoolSortBy::Apr,
            })
            .is_err()
        );
        assert!(
            validate_request(DiscoveryRequest {
                chain: ChainName::Base,
                lookback_hours: 24,
                limit: Some(0),
                sort_by: crate::screening::PoolSortBy::Apr,
            })
            .is_err()
        );
    }

    #[tokio::test]
    async fn pipeline_empty_hours_yields_empty_report() {
        let request = DiscoveryRequest {
            chain: ChainName::Base,
            lookback_hours: 1,
            limit: Some(50),
            sort_by: crate::screening::PoolSortBy::Apr,
        };
        let indexed = 1_000_u64;
        let rpc_head = indexed + 50;
        let policy = loose_policy();

        let report = discover_pools_with(
            request,
            &policy,
            rpc_head,
            |_id| async move { Ok(sample_meta(indexed)) },
            |_descriptor, _meta, _lookback| async move { Ok(Vec::new()) },
            |_d, _m, _p, _s, _e| async move { Ok(Vec::new()) },
        )
        .await
        .expect("discover");

        assert!(report.pools.is_empty());
        assert_eq!(report.sources.len(), 1);
        assert_eq!(report.sources[0].provider, "the_graph");
        assert_eq!(report.sources[0].chain, ChainName::Base);
        assert_eq!(
            report.sources[0].subgraph_id,
            DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID
        );
        assert_eq!(report.sources[0].indexed_block, indexed);
        assert_eq!(report.sources[0].rpc_head_block, rpc_head);
        assert_eq!(
            report.sources[0].indexed_at,
            Utc.timestamp_opt(TIP, 0).unwrap()
        );
    }

    #[tokio::test]
    async fn pipeline_applies_limit_after_aggregation_and_sort() {
        let request = DiscoveryRequest {
            chain: ChainName::Base,
            lookback_hours: 1,
            limit: Some(1),
            sort_by: crate::screening::PoolSortBy::Apr,
        };
        let key_low = PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address: address!("0x0000000000000000000000000000000000000001"),
        };
        let key_high = PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address: address!("0x0000000000000000000000000000000000000002"),
        };
        let indexed = 1_000_u64;
        let policy = loose_policy();

        let report = discover_pools_with(
            request,
            &policy,
            indexed,
            |_id| async move { Ok(sample_meta(indexed)) },
            move |_descriptor, _meta, _lookback| {
                let hours = vec![sample_hour(key_low, 1.0), sample_hour(key_high, 20.0)];
                async move { Ok(hours) }
            },
            |_d, _m, _p, _s, _e| async move { Ok(Vec::new()) },
        )
        .await
        .expect("discover");

        assert_eq!(report.pools.len(), 1);
        assert_eq!(report.pools[0].key.address, key_high.address);
    }

    #[tokio::test]
    async fn pipeline_filters_low_tvl_before_limit() {
        let request = DiscoveryRequest {
            chain: ChainName::Base,
            lookback_hours: 1,
            limit: Some(1),
            sort_by: crate::screening::PoolSortBy::Apr,
        };
        let key_junk = PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address: address!("0x0000000000000000000000000000000000000001"),
        };
        let key_good = PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address: address!("0x0000000000000000000000000000000000000002"),
        };
        let indexed = 1_000_u64;
        let policy = ScreeningPolicy {
            chains: vec![ChainName::Base],
            lookback_hours: 1,
            limit: 1,
            min_tvl_usd: 5_000.0,
            min_volume_usd: 0.0,
            min_pair_age_hours: 0.0,
            min_transaction_count: 0,
            min_volume_tvl_ratio: None,
            max_tvl_usd: None,
            min_gross_fee_apr_percent: None,
            min_fees_tvl_ratio: None,
            min_net_edge_rate: None,
            enrichment_cap: 50,
        };

        let report = discover_pools_with(
            request,
            &policy,
            indexed,
            |_id| async move { Ok(sample_meta(indexed)) },
            move |_descriptor, _meta, _lookback| {
                let mut junk = sample_hour(key_junk, 100.0);
                junk.tvl_usd = 100.0;
                let mut good = sample_hour(key_good, 1.0);
                good.tvl_usd = 10_000.0;
                async move { Ok(vec![junk, good]) }
            },
            |_d, _m, _p, _s, _e| async move { Ok(Vec::new()) },
        )
        .await
        .expect("discover");

        assert_eq!(report.pools.len(), 1);
        assert_eq!(report.pools[0].key.address, key_good.address);
    }

    #[tokio::test]
    async fn pipeline_rejects_stale_subgraph_before_fetching_hours() {
        let request = DiscoveryRequest {
            chain: ChainName::Base,
            lookback_hours: 1,
            limit: Some(10),
            sort_by: crate::screening::PoolSortBy::Apr,
        };
        let indexed = 1_000_u64;
        let rpc_head = indexed + MAX_LAG + 1;
        let mut hours_called = false;
        let policy = loose_policy();

        let err = discover_pools_with(
            request,
            &policy,
            rpc_head,
            |_id| async move { Ok(sample_meta(indexed)) },
            |_descriptor, _meta, _lookback| {
                hours_called = true;
                async move { Ok(Vec::new()) }
            },
            |_d, _m, _p, _s, _e| async move { Ok(Vec::new()) },
        )
        .await
        .expect_err("stale");

        assert!(format!("{err:#}").contains("exceeds maximum"));
        assert!(
            !hours_called,
            "hourly fetch must not run when freshness fails"
        );
    }

    #[tokio::test]
    async fn pipeline_rejects_unsupported_chain_before_io() {
        let request = DiscoveryRequest {
            chain: ChainName::Polygon,
            lookback_hours: 1,
            limit: Some(10),
            sort_by: crate::screening::PoolSortBy::Apr,
        };
        let mut meta_called = false;
        let policy = loose_policy();
        let err = discover_pools_with(
            request,
            &policy,
            1_000,
            |_id| {
                meta_called = true;
                async move { Ok(sample_meta(1_000)) }
            },
            |_d, _m, _l| async move { Ok(Vec::new()) },
            |_d, _m, _p, _s, _e| async move { Ok(Vec::new()) },
        )
        .await
        .expect_err("no source");
        assert!(format!("{err:#}").contains("screener source configured"));
        assert!(!meta_called);
    }

    #[test]
    fn merge_and_rank_sorts_across_chains() {
        let tip = Utc.timestamp_opt(TIP, 0).unwrap();
        let mut a = sample_hour(
            PoolKey {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                address: address!("0x0000000000000000000000000000000000000001"),
            },
            1.0,
        );
        a.tvl_usd = 1_000.0;
        let mut b = sample_hour(
            PoolKey {
                chain: ChainName::Ethereum,
                protocol: DexProtocol::UniswapV3,
                address: address!("0x0000000000000000000000000000000000000002"),
            },
            50.0,
        );
        b.tvl_usd = 1_000.0;

        let pools = vec![
            aggregate_pool_hours(&[a], TIP, TIP, 1).unwrap().remove(0),
            aggregate_pool_hours(&[b], TIP, TIP, 1).unwrap().remove(0),
        ];
        let report = merge_and_rank_snapshots(
            vec![
                SourceMetadata {
                    chain: ChainName::Base,
                    provider: "the_graph".into(),
                    subgraph_id: "a".into(),
                    deployment: "d".into(),
                    indexed_block: 1,
                    indexed_at: tip,
                    rpc_head_block: 1,
                },
                SourceMetadata {
                    chain: ChainName::Ethereum,
                    provider: "the_graph".into(),
                    subgraph_id: "b".into(),
                    deployment: "d".into(),
                    indexed_block: 2,
                    indexed_at: tip,
                    rpc_head_block: 2,
                },
            ],
            pools,
            10,
            crate::screening::PoolSortBy::Apr,
        )
        .expect("merge");
        assert_eq!(report.pools[0].key.chain, ChainName::Ethereum);
        assert_eq!(report.sources.len(), 2);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn merge_attaches_chain_errors() {
        let tip = Utc.timestamp_opt(TIP, 0).unwrap();
        let mut hour = sample_hour(
            PoolKey {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                address: address!("0x0000000000000000000000000000000000000001"),
            },
            1.0,
        );
        hour.tvl_usd = 1_000.0;
        let pools = aggregate_pool_hours(&[hour], TIP, TIP, 1).unwrap();
        let report = merge_and_rank_snapshots_with_errors(
            vec![SourceMetadata {
                chain: ChainName::Base,
                provider: "the_graph".into(),
                subgraph_id: "a".into(),
                deployment: "d".into(),
                indexed_block: 1,
                indexed_at: tip,
                rpc_head_block: 1,
            }],
            pools,
            10,
            vec![crate::screening::ChainDiscoveryError {
                chain: ChainName::Bnb,
                message: "no allocations".into(),
            }],
            crate::screening::PoolSortBy::Apr,
            None,
        )
        .expect("merge");
        assert_eq!(report.pools.len(), 1);
        assert_eq!(report.errors.len(), 1);
        assert_eq!(report.errors[0].chain, ChainName::Bnb);
    }

    // --- RPC head acquisition ------------------------------------------------

    const TEST_METADATA: ChainMetadata = ChainMetadata {
        name: ChainName::Base,
        id: 8_453,
        reference_assets: &[],
        settlement_token: Address::ZERO,
        native_token: Address::ZERO,
        nfpm: Address::ZERO,
        coingecko_platform: "test",
        receipt_policy: ReceiptPolicy {
            confirmations: 1,
            timeout: Duration::from_secs(1),
        },
    };

    #[derive(Clone)]
    struct TestChain {
        asserter: Asserter,
        url: Url,
    }

    impl Chain for TestChain {
        type Network = Ethereum;

        fn metadata(&self) -> &'static ChainMetadata {
            &TEST_METADATA
        }

        fn http_rpc_url(&self) -> &Url {
            &self.url
        }

        fn http_provider(self) -> impl Provider<Self::Network> {
            ProviderBuilder::new().connect_mocked_client(self.asserter)
        }

        fn write_provider(self, _signer: Signer) -> impl Provider<Self::Network> {
            ProviderBuilder::new().connect_mocked_client(self.asserter)
        }
    }

    #[tokio::test]
    async fn resolve_rpc_head_validates_chain_and_reads_block() {
        let asserter = Asserter::new();
        asserter.push_success(&8_453_u64);
        asserter.push_success(&12_345_u64);
        let chain = TestChain {
            asserter,
            url: Url::parse("http://localhost:8545").expect("url"),
        };
        let provider = chain.clone().http_provider();
        let head = resolve_rpc_head(ChainName::Base, &chain, &provider)
            .await
            .expect("head");
        assert_eq!(head, 12_345);
    }

    #[tokio::test]
    async fn resolve_rpc_head_rejects_chain_id_mismatch() {
        let asserter = Asserter::new();
        asserter.push_success(&1_u64); // wrong chain id
        let chain = TestChain {
            asserter,
            url: Url::parse("http://localhost:8545").expect("url"),
        };
        let provider = chain.clone().http_provider();
        let err = resolve_rpc_head(ChainName::Base, &chain, &provider)
            .await
            .expect_err("mismatch");
        assert!(format!("{err:#}").contains("chain mismatch"));
    }

    #[tokio::test]
    async fn resolve_rpc_head_rejects_request_chain_mismatch() {
        let asserter = Asserter::new();
        let chain = TestChain {
            asserter,
            url: Url::parse("http://localhost:8545").expect("url"),
        };
        let provider = chain.clone().http_provider();
        let err = resolve_rpc_head(ChainName::Ethereum, &chain, &provider)
            .await
            .expect_err("name mismatch");
        assert!(format!("{err:#}").contains("does not match provider chain"));
    }
}
