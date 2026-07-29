//! Paginated per-pool swap fetch with the same completeness guarantees as
//! hourly pages: block pin, page `_meta`, `id_gt` cursor, page cap, injectable
//! page source for offline tests.

use alloy::primitives::Address;
use eyre::Result;

use crate::{
    api::the_graph::{
        client::{SubgraphMeta, TheGraphClient},
        constants::{POOL_SWAP_MAX_PAGES, POOL_SWAP_PAGE_SIZE, POOL_SWAPS_QUERY},
        uniswap_v3::{
            descriptor::SubgraphDescriptor,
            parse::{parse_pool_swap_row, validate_swap_page_meta},
            types::PoolSwapRecord,
            wire::{PoolSwapPageData, PoolSwapVariables},
        },
    },
    chains::ChainName,
};

/// Fetch every swap for `pool` in `[window_start_unix, window_end_unix]` at the
/// pinned Subgraph block.
///
/// Pagination uses entity-id cursors (`id_gt`), page size
/// [`POOL_SWAP_PAGE_SIZE`], and fails after [`POOL_SWAP_MAX_PAGES`] rather than
/// returning a silently truncated set. Rows are **not** sorted by time — callers
/// sort by `(timestamp, logIndex)` before markout (KTD2).
///
/// Unparseable rows are skipped with a warning; transport errors, meta mismatch,
/// non-advancing cursors, and the page cap fail the fetch.
///
/// # Errors
///
/// Transport/GraphQL failures, page meta mismatches, non-advancing cursors, or
/// page cap.
pub async fn fetch_pool_swaps(
    client: &TheGraphClient,
    descriptor: &SubgraphDescriptor,
    meta: &SubgraphMeta,
    pool: Address,
    window_start_unix: i64,
    window_end_unix: i64,
) -> Result<Vec<PoolSwapRecord>> {
    let subgraph_id = descriptor.subgraph_id.clone();
    fetch_pool_swaps_with(
        descriptor.chain,
        meta,
        pool,
        window_start_unix,
        window_end_unix,
        |variables| {
            let subgraph_id = subgraph_id.clone();
            async move {
                client
                    .graphql::<PoolSwapPageData, _>(
                        &subgraph_id,
                        "PoolSwaps",
                        POOL_SWAPS_QUERY,
                        &variables,
                    )
                    .await
            }
        },
    )
    .await
}

/// Core swap pagination loop with an injectable page source (unit tests).
pub(crate) async fn fetch_pool_swaps_with<F, Fut>(
    chain: ChainName,
    meta: &SubgraphMeta,
    pool: Address,
    window_start_unix: i64,
    window_end_unix: i64,
    mut fetch_page: F,
) -> Result<Vec<PoolSwapRecord>>
where
    F: FnMut(PoolSwapVariables) -> Fut,
    Fut: std::future::Future<Output = Result<PoolSwapPageData>>,
{
    if window_end_unix < window_start_unix {
        eyre::bail!("swap window end {window_end_unix} is before start {window_start_unix}");
    }

    let pool_hex = format!("{pool:#x}");
    let mut cursor = String::new();
    let mut pages = 0_u32;
    let mut records = Vec::new();

    loop {
        pages += 1;
        if pages > POOL_SWAP_MAX_PAGES {
            eyre::bail!(
                "swaps pagination exceeded {POOL_SWAP_MAX_PAGES} pages; refusing incomplete data"
            );
        }

        let variables = PoolSwapVariables {
            indexed_block: meta.block_number,
            pool: pool_hex.clone(),
            window_start: window_start_unix,
            window_end: window_end_unix,
            last_id: cursor.clone(),
            first: POOL_SWAP_PAGE_SIZE,
        };
        let page = fetch_page(variables).await?;
        validate_swap_page_meta(&page, meta)?;

        let row_count = page.swaps.len();
        for row in &page.swaps {
            match parse_pool_swap_row(pool, row) {
                Ok(record) => records.push(record),
                Err(err) => {
                    tracing::warn!(
                        chain = %chain,
                        pool = %pool,
                        error = %err,
                        "skipping unparseable swaps row"
                    );
                }
            }
        }

        if row_count < POOL_SWAP_PAGE_SIZE as usize {
            break;
        }
        let next = page
            .swaps
            .last()
            .map(|row| row.id.clone())
            .ok_or_else(|| eyre::eyre!("full swaps page missing entity ids"))?;
        if next <= cursor {
            eyre::bail!(
                "swaps cursor did not advance lexicographically (was {cursor:?}, next {next:?})"
            );
        }
        cursor = next;
    }

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::the_graph::{
        constants::POOL_SWAP_PAGE_SIZE,
        uniswap_v3::wire::{PageBlockWire, PageMetaWire, fixture_swap_page},
    };
    use alloy::primitives::address;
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

    fn test_pool() -> Address {
        address!("0x0000000000000000000000000000000000000aaa")
    }

    #[tokio::test]
    async fn short_page_stops_pagination() {
        let meta = pinned_meta();
        let page = fixture_swap_page();
        let mut calls = 0_u32;
        let records = fetch_pool_swaps_with(
            ChainName::Base,
            &meta,
            test_pool(),
            1_700_000_000,
            1_700_010_000,
            |_vars| {
                calls += 1;
                let page = page.clone();
                async move { Ok(page) }
            },
        )
        .await
        .expect("fetch");
        assert_eq!(calls, 1);
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].taker_direction, -1); // positive amount0
        assert_eq!(records[1].taker_direction, 1); // negative amount0
    }

    #[tokio::test]
    async fn non_advancing_cursor_fails() {
        let meta = pinned_meta();
        let mut full = fixture_swap_page();
        let template = full.swaps[0].clone();
        let mut rows = Vec::with_capacity(POOL_SWAP_PAGE_SIZE as usize);
        for index in 0..POOL_SWAP_PAGE_SIZE {
            let mut row = template.clone();
            row.id = format!("id-{index:04}");
            rows.push(row);
        }
        full.swaps = rows;

        let mut calls = 0_u32;
        let error = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_vars| {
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
    async fn page_cap_fails_rather_than_truncating() {
        let meta = pinned_meta();
        let template = fixture_swap_page().swaps[0].clone();
        let mut page_num = 0_u32;

        let error = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_vars| {
            page_num += 1;
            let mut rows = Vec::with_capacity(POOL_SWAP_PAGE_SIZE as usize);
            for index in 0..POOL_SWAP_PAGE_SIZE {
                let mut row = template.clone();
                let seq = (page_num - 1)
                    .saturating_mul(POOL_SWAP_PAGE_SIZE)
                    .saturating_add(index);
                row.id = format!("page-id-{seq:08}");
                rows.push(row);
            }
            let page = PoolSwapPageData {
                meta: Some(PageMetaWire {
                    block: Some(PageBlockWire {
                        number: Some(json!(meta.block_number)),
                    }),
                    deployment: Some(meta.deployment.clone()),
                }),
                swaps: rows,
            };
            async move { Ok(page) }
        })
        .await
        .expect_err("cap");
        assert!(format!("{error:#}").contains("exceeded"));
        assert_eq!(page_num, POOL_SWAP_MAX_PAGES);
    }

    #[tokio::test]
    async fn meta_mismatch_fails() {
        let meta = pinned_meta();
        let mut page = fixture_swap_page();
        page.meta.as_mut().unwrap().deployment = Some("other".into());
        let error = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect_err("deployment");
        assert!(format!("{error:#}").contains("deployment"));
    }

    #[tokio::test]
    async fn unparseable_rows_skipped() {
        let meta = pinned_meta();
        let mut page = fixture_swap_page();
        page.swaps[0].origin = "not-an-address".into();
        page.swaps[1].amount_usd = json!("NaN");
        // third row stays valid

        let records = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect("partial ok");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].entity_id, "0xtx_ccc#2");
    }

    #[tokio::test]
    async fn all_unparseable_yields_empty_ok() {
        let meta = pinned_meta();
        let mut page = fixture_swap_page();
        for row in &mut page.swaps {
            row.origin.clear();
        }
        let records = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_| {
            let page = page.clone();
            async move { Ok(page) }
        })
        .await
        .expect("empty ok");
        assert!(records.is_empty());
    }

    #[tokio::test]
    async fn transport_failure_fails_fetch() {
        let meta = pinned_meta();
        let error = fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 1, 2, |_| async {
            eyre::bail!("simulated GraphQL transport failure")
        })
        .await
        .expect_err("transport");
        assert!(format!("{error:#}").contains("transport"));
    }

    #[tokio::test]
    async fn inverted_window_fails() {
        let meta = pinned_meta();
        let error =
            fetch_pool_swaps_with(ChainName::Base, &meta, test_pool(), 100, 50, |_| async {
                unreachable!("no page fetch")
            })
            .await
            .expect_err("window");
        assert!(format!("{error:#}").contains("before start"));
    }
}
