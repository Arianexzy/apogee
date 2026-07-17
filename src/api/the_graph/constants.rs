//! Tunables and GraphQL documents for The Graph integrations.
//!
//! HTTP client settings apply to all gateway requests. Uniswap V3 pagination
//! and query strings are used only by the hourly pool adapter.

use std::time::Duration;

// --- HTTP client -----------------------------------------------------------

/// Maximum attempts per GraphQL request (initial try plus retries).
pub const MAX_ATTEMPTS: u32 = 5;

/// TCP connect timeout for gateway requests.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Full request timeout covering headers and response body download.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Initial retry backoff; doubles each attempt (200 ms → 400 → 800 → 1.6 s).
pub const INITIAL_BACKOFF: Duration = Duration::from_millis(200);

/// Maximum characters of untrusted response text embedded in error messages.
pub const ERROR_BODY_CHARS: usize = 1_000;

// --- Base Uniswap V3 source registry ---------------------------------------

/// Default Base Uniswap V3 Subgraph id on The Graph Network.
///
/// Override at runtime with [`BASE_SUBGRAPH_ID_ENV`] without recompiling.
pub const DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID: &str =
    "43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG";

/// Maximum allowed distance (in Base blocks) between the RPC head and the
/// Subgraph indexed block before discovery rejects the source as stale.
pub const BASE_MAX_INDEX_LAG_BLOCKS: u64 = 300;

/// Environment variable that optionally overrides [`DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID`].
pub const BASE_SUBGRAPH_ID_ENV: &str = "BASE_UNISWAP_V3_SUBGRAPH_ID";

// --- Uniswap V3 hourly pagination ------------------------------------------

/// `first` argument for each `poolHourDatas` page.
pub const POOL_HOUR_PAGE_SIZE: u32 = 1_000;

/// Hard stop on cursor pages so incomplete scans fail loudly instead of
/// returning a partial universe of pools.
pub const POOL_HOUR_MAX_PAGES: u32 = 100;

/// Length of one Uniswap V3 hourly bucket in seconds (indexed window math).
pub const SECONDS_PER_HOUR: i64 = 3_600;

// --- GraphQL documents -----------------------------------------------------

/// Query Subgraph indexing metadata (`_meta`).
///
/// Used to pin subsequent data pages to a consistent block and deployment.
pub const SUBGRAPH_META_QUERY: &str = r#"
query SubgraphMeta {
  _meta {
    block {
      number
      hash
      timestamp
    }
    deployment
    hasIndexingErrors
  }
}
"#;

/// Block-pinned, cursor-paginated Uniswap V3 hourly pool query.
///
/// Variables: `indexedBlock`, `windowStart`, `lastId`, `first`.
/// Each page also returns `_meta` so the client can verify pin consistency.
///
/// Price is requested as `sqrtPrice` only (Q64.96). Subgraph `token0Price` /
/// `token1Price` are intentionally omitted; they are redundant with sqrt price
/// for our snapshot model and can be derived if a UI needs human units.
pub const POOL_HOUR_DATAS_QUERY: &str = r#"
query PoolHourDatas(
  $indexedBlock: Int!
  $windowStart: Int!
  $lastId: String!
  $first: Int!
) {
  _meta(block: { number: $indexedBlock }) {
    block {
      number
    }
    deployment
  }
  poolHourDatas(
    block: { number: $indexedBlock }
    where: { periodStartUnix_gte: $windowStart, id_gt: $lastId }
    orderBy: id
    orderDirection: asc
    first: $first
  ) {
    id
    periodStartUnix
    liquidity
    sqrtPrice
    tick
    tvlUSD
    volumeUSD
    feesUSD
    txCount
    pool {
      id
      createdAtTimestamp
      feeTier
      token0 {
        id
        symbol
        decimals
      }
      token1 {
        id
        symbol
        decimals
      }
    }
  }
}
"#;
