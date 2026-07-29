//! Tunables and GraphQL documents for The Graph integrations.
//!
//! HTTP client settings apply to all gateway requests. Uniswap V3 pagination
//! and query strings are used by the hourly pool adapter and the per-pool swap
//! fetch.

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

// --- Uniswap V3 source registry (per chain) --------------------------------
//
// Max index lag is in **chain blocks**. Rough wall-clock targets are on the
// order of tens of minutes; prefer slightly loose limits over false failures.

/// Default Base Uniswap V3 Subgraph id on The Graph Network.
pub const DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID: &str =
    "43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG";

/// Maximum allowed Base blocks between RPC head and Subgraph indexed block.
pub const BASE_MAX_INDEX_LAG_BLOCKS: u64 = 300;

/// Environment variable that optionally overrides the Base Subgraph id.
pub const BASE_SUBGRAPH_ID_ENV: &str = "BASE_UNISWAP_V3_SUBGRAPH_ID";

/// Default Ethereum mainnet Uniswap V3 Subgraph id (Uniswap docs / Graph Network).
pub const DEFAULT_ETHEREUM_UNISWAP_V3_SUBGRAPH_ID: &str =
    "5zvR82QoaXYFyDEKLZ9t6v9adgnptxYpKpSbxtgVENFV";

/// ~20 minutes at ~12s blocks; slightly loose for public RPC lag.
pub const ETHEREUM_MAX_INDEX_LAG_BLOCKS: u64 = 100;

/// Environment variable that optionally overrides the Ethereum Subgraph id.
pub const ETHEREUM_SUBGRAPH_ID_ENV: &str = "ETHEREUM_UNISWAP_V3_SUBGRAPH_ID";

/// Default Arbitrum Uniswap V3 Subgraph id on The Graph Network.
pub const DEFAULT_ARBITRUM_UNISWAP_V3_SUBGRAPH_ID: &str =
    "FbCGRftH4a3yZugY7TnbYgPJVEv2LvMT6oF1fxPe9aJM";

/// ~12–15 minutes at ~0.25s Arbitrum blocks.
pub const ARBITRUM_MAX_INDEX_LAG_BLOCKS: u64 = 3_000;

/// Environment variable that optionally overrides the Arbitrum Subgraph id.
pub const ARBITRUM_SUBGRAPH_ID_ENV: &str = "ARBITRUM_UNISWAP_V3_SUBGRAPH_ID";

/// Default BNB Chain Uniswap V3 Subgraph id (community deployment on The Graph).
///
/// Previous id `2uChMXCXdR5Dp97MLTXxN9ZicRvKxQR5qsYyVoV2ge7M` had no Network
/// allocations (`subgraph not found: no allocations`). Override anytime with
/// [`BNB_SUBGRAPH_ID_ENV`] if this deploy loses indexers.
pub const DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID: &str = "G5MUbSBM7Nsrm9tH2tGQUiAF4SZDGf2qeo1xPLYjKr7K";

/// ~15 minutes at ~3s BNB blocks.
pub const BNB_MAX_INDEX_LAG_BLOCKS: u64 = 300;

/// Environment variable that optionally overrides the BNB Subgraph id.
pub const BNB_SUBGRAPH_ID_ENV: &str = "BNB_UNISWAP_V3_SUBGRAPH_ID";

// --- Uniswap V3 hourly pagination ------------------------------------------

/// `first` argument for each `poolHourDatas` page.
pub const POOL_HOUR_PAGE_SIZE: u32 = 1_000;

/// Hard stop on cursor pages so incomplete scans fail loudly instead of
/// returning a partial universe of pools.
pub const POOL_HOUR_MAX_PAGES: u32 = 100;

/// Length of one Uniswap V3 hourly bucket in seconds (indexed window math).
pub const SECONDS_PER_HOUR: i64 = 3_600;

// --- Uniswap V3 swap pagination (per pool) ---------------------------------

/// `first` argument for each `swaps` page.
pub const POOL_SWAP_PAGE_SIZE: u32 = 1_000;

/// Hard stop on swap cursor pages so incomplete scans fail loudly.
pub const POOL_SWAP_MAX_PAGES: u32 = 200;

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

/// Block-pinned, cursor-paginated Uniswap V3 swaps for one pool.
///
/// Variables: `indexedBlock`, `pool`, `windowStart`, `windowEnd`, `lastId`, `first`.
/// Ordered by entity `id` ascending with `id_gt` cursoring (complete enumeration;
/// callers sort by `(timestamp, logIndex)` for markout). Each page returns `_meta`
/// for pin consistency.
pub const POOL_SWAPS_QUERY: &str = r#"
query PoolSwaps(
  $indexedBlock: Int!
  $pool: String!
  $windowStart: Int!
  $windowEnd: Int!
  $lastId: String!
  $first: Int!
) {
  _meta(block: { number: $indexedBlock }) {
    block {
      number
    }
    deployment
  }
  swaps(
    block: { number: $indexedBlock }
    where: {
      pool: $pool
      timestamp_gte: $windowStart
      timestamp_lte: $windowEnd
      id_gt: $lastId
    }
    orderBy: id
    orderDirection: asc
    first: $first
  ) {
    id
    timestamp
    tick
    amountUSD
    amount0
    amount1
    origin
    logIndex
  }
}
"#;
