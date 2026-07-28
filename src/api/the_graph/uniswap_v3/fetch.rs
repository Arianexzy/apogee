//! Paginated hourly pool fetch, cursor control, and duplicate handling.
//!
//! Orchestrates GraphQL page requests against a pinned block, validates each
//! page's `_meta`, converts rows, and merges them with deduplication rules.

use std::collections::HashMap;

use alloy::primitives::{Address, aliases::U160};
use eyre::Result;

use crate::{
    api::the_graph::{
        client::{SubgraphMeta, TheGraphClient},
        constants::{POOL_HOUR_DATAS_QUERY, POOL_HOUR_MAX_PAGES, POOL_HOUR_PAGE_SIZE},
        uniswap_v3::{
            descriptor::SubgraphDescriptor,
            parse::{parse_pool_hour_row, validate_page_meta},
            types::PoolHourRecord,
            window::hourly_window,
            wire::{PoolHourPageData, PoolHourVariables},
        },
    },
    chains::ChainName,
};

/// Fetch all Uniswap V3 hourly pool rows in the indexed lookback window.
///
/// Uses `meta` (from a prior `_meta` query) to:
/// - pin every page to `meta.block_number`
/// - size the window from `meta.block_timestamp_unix`
/// - reject pages whose deployment/block diverge from `meta`
///
/// Pagination uses entity-id cursors (`id_gt`), page size
/// [`POOL_HOUR_PAGE_SIZE`], and fails after [`POOL_HOUR_MAX_PAGES`] rather than
/// returning a silently truncated set.
///
/// Does not compare Subgraph lag to an RPC head (that is the discovery service).
///
/// Unparseable individual rows (empty token symbols, bad addresses, non-finite
/// USD, etc.) are **skipped with a warning** so one dirty Subgraph entity does
/// not abort the whole chain. Transport failures, page `_meta` mismatches,
/// conflicting duplicates, non-advancing cursors, and the page cap still fail
/// the fetch.
///
/// # Errors
///
/// Transport/GraphQL failures, window math errors, page meta mismatches,
/// conflicting duplicates / pool metadata changes, non-advancing cursors, or
/// page cap.
pub async fn fetch_pool_hours(
    client: &TheGraphClient,
    descriptor: &SubgraphDescriptor,
    meta: &SubgraphMeta,
    lookback_hours: u32,
) -> Result<Vec<PoolHourRecord>> {
    let subgraph_id = descriptor.subgraph_id.clone();
    fetch_pool_hours_with(descriptor.chain, meta, lookback_hours, |variables| {
        let subgraph_id = subgraph_id.clone();
        async move {
            client
                .graphql::<PoolHourPageData, _>(
                    &subgraph_id,
                    "PoolHourDatas",
                    POOL_HOUR_DATAS_QUERY,
                    &variables,
                )
                .await
        }
    })
    .await
}

/// Core pagination loop with an injectable page source (used by unit tests).
async fn fetch_pool_hours_with<F, Fut>(
    chain: ChainName,
    meta: &SubgraphMeta,
    lookback_hours: u32,
    mut fetch_page: F,
) -> Result<Vec<PoolHourRecord>>
where
    F: FnMut(PoolHourVariables) -> Fut,
    Fut: std::future::Future<Output = Result<PoolHourPageData>>,
{
    let (window_start, _window_end) = hourly_window(meta.block_timestamp_unix, lookback_hours)?;
    let mut cursor = String::new();
    let mut pages = 0_u32;
    let mut records = Vec::new();
    let mut seen: HashMap<(Address, i64), RecordFingerprint> = HashMap::new();
    let mut pool_meta: HashMap<Address, PoolIdentity> = HashMap::new();

    loop {
        pages += 1;
        if pages > POOL_HOUR_MAX_PAGES {
            eyre::bail!(
                "poolHourDatas pagination exceeded {POOL_HOUR_MAX_PAGES} pages; refusing incomplete data"
            );
        }

        let variables = PoolHourVariables {
            indexed_block: meta.block_number,
            window_start,
            last_id: cursor.clone(),
            first: POOL_HOUR_PAGE_SIZE,
        };
        let page = fetch_page(variables).await?;
        validate_page_meta(&page, meta)?;

        let row_count = page.pool_hour_datas.len();
        for row in &page.pool_hour_datas {
            match parse_pool_hour_row(chain, row) {
                Ok(record) => {
                    ingest_record(record, &mut records, &mut seen, &mut pool_meta)?;
                }
                Err(err) => {
                    tracing::warn!(
                        chain = %chain,
                        error = %err,
                        "skipping unparseable poolHourDatas row"
                    );
                }
            }
        }

        if row_count < POOL_HOUR_PAGE_SIZE as usize {
            break;
        }
        let next = page
            .pool_hour_datas
            .last()
            .map(|row| row.id.clone())
            .ok_or_else(|| eyre::eyre!("full poolHourDatas page missing entity ids"))?;
        if next <= cursor {
            eyre::bail!(
                "poolHourDatas cursor did not advance lexicographically (was {cursor:?}, next {next:?})"
            );
        }
        cursor = next;
    }

    Ok(records)
}

/// Immutable pool attributes that must not change across hourly rows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PoolIdentity {
    token0: Address,
    token1: Address,
    fee_tier_ppm: u32,
    created_at_unix: i64,
    token0_symbol: String,
    token1_symbol: String,
    token0_decimals: u8,
    token1_decimals: u8,
}

/// Content fingerprint for deduplicating `(pool, period)` rows.
///
/// USD values are compared via `f64::to_bits` so equal observations match
/// exactly and conflicting observations fail closed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordFingerprint {
    entity_id: String,
    tick: i32,
    sqrt_price_x96: U160,
    liquidity: u128,
    tvl_bits: u64,
    volume_bits: u64,
    fees_bits: u64,
    transaction_count: u64,
    identity: PoolIdentity,
}

/// Append `record` if new; ignore identical duplicates; error on conflicts.
///
/// Also enforces that pool metadata (tokens, fee, creation time) is stable for
/// a given pool address across the scan.
fn ingest_record(
    record: PoolHourRecord,
    records: &mut Vec<PoolHourRecord>,
    seen: &mut HashMap<(Address, i64), RecordFingerprint>,
    pool_meta: &mut HashMap<Address, PoolIdentity>,
) -> Result<()> {
    let identity = PoolIdentity {
        token0: record.token0.address,
        token1: record.token1.address,
        fee_tier_ppm: record.fee_tier_ppm,
        created_at_unix: record.created_at_unix,
        token0_symbol: record.token0.symbol.clone(),
        token1_symbol: record.token1.symbol.clone(),
        token0_decimals: record.token0.decimals,
        token1_decimals: record.token1.decimals,
    };
    match pool_meta.entry(record.key.address) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(identity.clone());
        }
        std::collections::hash_map::Entry::Occupied(slot) => {
            if slot.get() != &identity {
                eyre::bail!(
                    "pool {} metadata changed between hourly rows",
                    record.key.address
                );
            }
        }
    }

    let fingerprint = RecordFingerprint {
        entity_id: record.entity_id.clone(),
        tick: record.tick,
        sqrt_price_x96: record.sqrt_price_x96,
        liquidity: record.liquidity,
        tvl_bits: record.tvl_usd.to_bits(),
        volume_bits: record.volume_usd.to_bits(),
        fees_bits: record.fees_usd.to_bits(),
        transaction_count: record.transaction_count,
        identity,
    };
    let dedup_key = (record.key.address, record.period_start_unix);
    match seen.entry(dedup_key) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(fingerprint);
            records.push(record);
        }
        std::collections::hash_map::Entry::Occupied(slot) => {
            if slot.get() != &fingerprint {
                eyre::bail!(
                    "conflicting duplicate poolHourDatas for pool {} period {}",
                    record.key.address,
                    record.period_start_unix
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::the_graph::{
        constants::POOL_HOUR_PAGE_SIZE,
        uniswap_v3::wire::{PageBlockWire, PageMetaWire, fixture_page},
    };
    use serde_json::json;

    fn pinned_meta() -> SubgraphMeta {
        SubgraphMeta {
            block_number: 20_000_000,
            block_hash: "0xabc".to_string(),
            block_timestamp_unix: 1_700_001_234,
            deployment: "QmTestDeploymentBaseV3".to_string(),
            has_indexing_errors: false,
        }
    }

    #[test]
    fn ignores_identical_duplicates_and_rejects_conflicts() {
        let page = fixture_page();
        let row = page.pool_hour_datas[0].clone();
        let first = parse_pool_hour_row(ChainName::Base, &row).expect("first");
        let mut records = Vec::new();
        let mut seen = HashMap::new();
        let mut pool_meta = HashMap::new();
        ingest_record(first.clone(), &mut records, &mut seen, &mut pool_meta).expect("insert");
        ingest_record(first, &mut records, &mut seen, &mut pool_meta).expect("identical");
        assert_eq!(records.len(), 1);

        let mut conflict = parse_pool_hour_row(ChainName::Base, &row).expect("conflict base");
        conflict.volume_usd = 999.0;
        let error =
            ingest_record(conflict, &mut records, &mut seen, &mut pool_meta).expect_err("conflict");
        assert!(format!("{error:#}").contains("conflicting duplicate"));
    }

    #[test]
    fn rejects_pool_metadata_changes() {
        let page = fixture_page();
        let row_a = page.pool_hour_datas[0].clone();
        let mut row_b = page.pool_hour_datas[2].clone();
        row_b.pool.fee_tier = json!("500");
        let mut records = Vec::new();
        let mut seen = HashMap::new();
        let mut pool_meta = HashMap::new();
        ingest_record(
            parse_pool_hour_row(ChainName::Base, &row_a).unwrap(),
            &mut records,
            &mut seen,
            &mut pool_meta,
        )
        .unwrap();
        let error = ingest_record(
            parse_pool_hour_row(ChainName::Base, &row_b).unwrap(),
            &mut records,
            &mut seen,
            &mut pool_meta,
        )
        .expect_err("meta change");
        assert!(format!("{error:#}").contains("metadata changed"));
    }

    #[tokio::test]
    async fn stops_pagination_on_short_page() {
        let meta = pinned_meta();
        let page = fixture_page();
        let mut calls = 0_u32;
        let records = fetch_pool_hours_with(ChainName::Base, &meta, 24, |_vars| {
            calls += 1;
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect("fetch");
        assert_eq!(calls, 1);
        assert_eq!(records.len(), 3);
    }

    #[tokio::test]
    async fn rejects_non_advancing_cursor() {
        let meta = pinned_meta();
        let mut full = fixture_page();
        let template = full.pool_hour_datas[0].clone();
        let mut rows = Vec::with_capacity(POOL_HOUR_PAGE_SIZE as usize);
        for index in 0..POOL_HOUR_PAGE_SIZE {
            let mut row = template.clone();
            row.id = format!("id-{index:04}");
            row.period_start_unix = json!(1_700_000_000 + i64::from(index));
            rows.push(row);
        }
        full.pool_hour_datas = rows;

        let mut calls = 0_u32;
        let error = fetch_pool_hours_with(ChainName::Base, &meta, 1, |_vars| {
            calls += 1;
            let page = full.clone();
            async move { Ok(page) }
        })
        .await
        .expect_err("cursor");
        assert!(calls >= 2);
        assert!(format!("{error:#}").contains("did not advance"));
    }

    #[tokio::test]
    async fn fails_at_page_cap() {
        let meta = pinned_meta();
        let template = fixture_page().pool_hour_datas[0].clone();
        let mut page_num = 0_u32;

        let error = fetch_pool_hours_with(ChainName::Base, &meta, 1, |_vars| {
            page_num += 1;
            let mut rows = Vec::with_capacity(POOL_HOUR_PAGE_SIZE as usize);
            for index in 0..POOL_HOUR_PAGE_SIZE {
                let mut row = template.clone();
                let seq = (page_num - 1)
                    .saturating_mul(POOL_HOUR_PAGE_SIZE)
                    .saturating_add(index);
                row.id = format!("page-id-{seq:08}");
                row.period_start_unix = json!(1_600_000_000_i64 + i64::from(seq));
                row.pool.id = format!("0x{:040x}", u128::from(seq) + 1);
                rows.push(row);
            }
            let page = PoolHourPageData {
                meta: Some(PageMetaWire {
                    block: Some(PageBlockWire {
                        number: Some(json!(meta.block_number)),
                    }),
                    deployment: Some(meta.deployment.clone()),
                }),
                pool_hour_datas: rows,
            };
            async move { Ok(page) }
        })
        .await
        .expect_err("cap");
        assert!(format!("{error:#}").contains("exceeded"));
        assert_eq!(page_num, POOL_HOUR_MAX_PAGES);
    }

    #[tokio::test]
    async fn rejects_page_meta_mismatch() {
        let meta = pinned_meta();
        let mut page = fixture_page();
        page.meta.as_mut().unwrap().deployment = Some("other".to_string());
        let error = fetch_pool_hours_with(ChainName::Base, &meta, 24, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect_err("deployment");
        assert!(format!("{error:#}").contains("deployment"));
    }

    #[tokio::test]
    async fn skips_unparseable_rows_and_keeps_valid_ones() {
        let meta = pinned_meta();
        let mut page = fixture_page();
        // Empty symbol on first pool's first hourly row (pool 0x…aaa).
        page.pool_hour_datas[0].pool.token0.symbol = String::new();
        // Invalid address on the middle row (pool 0x…bbb).
        page.pool_hour_datas[1].pool.id = "not-an-address".to_string();
        // Third row stays valid (second hour for pool 0x…aaa).

        let records = fetch_pool_hours_with(ChainName::Base, &meta, 24, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect("fetch should succeed despite dirty rows");

        assert_eq!(records.len(), 1, "only the valid row should remain");
        assert_eq!(records[0].token0.symbol, "USDC");
        assert_eq!(records[0].token1.symbol, "WETH");
        assert_eq!(records[0].period_start_unix, 1_700_003_600);
    }

    #[tokio::test]
    async fn all_unparseable_rows_yield_empty_ok() {
        let meta = pinned_meta();
        let mut page = fixture_page();
        for row in &mut page.pool_hour_datas {
            row.pool.token0.symbol.clear();
        }

        let records = fetch_pool_hours_with(ChainName::Base, &meta, 24, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect("all-bad page is Ok(empty), not Err");
        assert!(records.is_empty());
    }

    #[tokio::test]
    async fn transport_error_still_fails_fetch() {
        let meta = pinned_meta();
        let error = fetch_pool_hours_with(ChainName::Base, &meta, 24, |_| async {
            eyre::bail!("simulated GraphQL transport failure")
        })
        .await
        .expect_err("transport");
        assert!(format!("{error:#}").contains("transport"));
    }
}
