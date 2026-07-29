//! Private Serde types matching the Uniswap V3 Subgraph GraphQL schema.
//!
//! These types intentionally stay module-private. Callers consume
//! [`super::PoolHourRecord`], not GraphQL field shapes. Numeric Subgraph fields
//! are left as [`serde_json::Value`] so string- and number-encoded BigInts both
//! parse cleanly.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// GraphQL variables for a single block-pinned `poolHourDatas` page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PoolHourVariables {
    /// Block number from the pinned `_meta` snapshot.
    pub indexed_block: u64,
    /// Inclusive lower bound on `periodStartUnix` (Unix seconds).
    pub window_start: i64,
    /// Cursor: previous page's last entity `id`, or empty on the first page.
    pub last_id: String,
    /// Page size (`first`); always [`crate::api::the_graph::constants::POOL_HOUR_PAGE_SIZE`].
    pub first: u32,
}

/// One GraphQL `data` payload for a `poolHourDatas` page (plus page `_meta`).
///
/// `pool_hour_datas` is required: a legitimate empty page is `[]`. A missing or
/// null collection is treated as a malformed response (not an empty result).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct PoolHourPageData {
    #[serde(rename = "_meta")]
    pub meta: Option<PageMetaWire>,
    #[serde(rename = "poolHourDatas")]
    pub pool_hour_datas: Vec<PoolHourWire>,
}

/// Page-level `_meta` used to confirm the response stays on the pinned block.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct PageMetaWire {
    pub block: Option<PageBlockWire>,
    pub deployment: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct PageBlockWire {
    pub number: Option<Value>,
}

/// One `PoolHourData` entity as returned by the Subgraph.
#[derive(Debug, Deserialize, Clone)]
pub(super) struct PoolHourWire {
    pub id: String,
    #[serde(rename = "periodStartUnix")]
    pub period_start_unix: Value,
    pub liquidity: Value,
    #[serde(rename = "sqrtPrice")]
    pub sqrt_price: Value,
    pub tick: Value,
    #[serde(rename = "tvlUSD")]
    pub tvl_usd: Value,
    #[serde(rename = "volumeUSD")]
    pub volume_usd: Value,
    #[serde(rename = "feesUSD")]
    pub fees_usd: Value,
    #[serde(rename = "txCount")]
    pub tx_count: Value,
    pub pool: PoolWire,
}

/// Nested pool entity on each hourly row.
#[derive(Debug, Deserialize, Clone)]
pub(super) struct PoolWire {
    pub id: String,
    #[serde(rename = "createdAtTimestamp")]
    pub created_at_timestamp: Value,
    #[serde(rename = "feeTier")]
    pub fee_tier: Value,
    pub token0: TokenWire,
    pub token1: TokenWire,
}

/// Nested token entity (`token0` / `token1`).
#[derive(Debug, Deserialize, Clone)]
pub(super) struct TokenWire {
    pub id: String,
    pub symbol: String,
    pub decimals: Value,
}

/// Load the checked-in Base fixture page for offline unit tests.
#[cfg(test)]
pub(super) fn fixture_page() -> PoolHourPageData {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/the_graph/base_pool_hours_page.json"
    ));
    serde_json::from_str(raw).expect("fixture json")
}

/// GraphQL variables for a single block-pinned `swaps` page for one pool.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PoolSwapVariables {
    /// Block number from the pinned `_meta` snapshot.
    pub indexed_block: u64,
    /// Pool address (lowercase hex) filter.
    pub pool: String,
    /// Inclusive lower bound on swap `timestamp` (Unix seconds).
    pub window_start: i64,
    /// Inclusive upper bound on swap `timestamp` (Unix seconds).
    pub window_end: i64,
    /// Cursor: previous page's last entity `id`, or empty on the first page.
    pub last_id: String,
    /// Page size (`first`).
    pub first: u32,
}

/// One GraphQL `data` payload for a `swaps` page (plus page `_meta`).
#[derive(Debug, Clone, Deserialize)]
pub(super) struct PoolSwapPageData {
    #[serde(rename = "_meta")]
    pub meta: Option<PageMetaWire>,
    pub swaps: Vec<PoolSwapWire>,
}

/// One `Swap` entity as returned by the Subgraph.
#[derive(Debug, Deserialize, Clone)]
pub(super) struct PoolSwapWire {
    pub id: String,
    pub timestamp: Value,
    pub tick: Value,
    #[serde(rename = "amountUSD")]
    pub amount_usd: Value,
    pub amount0: Value,
    pub amount1: Value,
    pub origin: String,
    #[serde(rename = "logIndex")]
    pub log_index: Value,
}

/// Load the checked-in Base swap fixture page for offline unit tests.
#[cfg(test)]
pub(super) fn fixture_swap_page() -> PoolSwapPageData {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/the_graph/base_pool_swaps_page.json"
    ));
    serde_json::from_str(raw).expect("swap fixture json")
}
