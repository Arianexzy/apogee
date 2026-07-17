use std::time::Duration;

/// Maximum HTTP attempts for a single GraphQL request (initial try + retries).
pub const MAX_ATTEMPTS: u32 = 5;

/// TCP connect timeout for The Graph gateway requests.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Full request timeout for The Graph gateway requests (headers + body).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Initial retry backoff; doubles each attempt (200 ms, 400 ms, 800 ms, 1.6 s).
pub const INITIAL_BACKOFF: Duration = Duration::from_millis(200);

/// Maximum characters of untrusted response text included in error messages.
pub const ERROR_BODY_CHARS: usize = 1_000;

/// Default Base Uniswap V3 Subgraph ID on The Graph Network.
pub const DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID: &str =
    "43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG";

/// Maximum allowed Base RPC head lag behind the Subgraph indexed block.
pub const BASE_MAX_INDEX_LAG_BLOCKS: u64 = 300;

/// Optional env override for the compiled Base Uniswap V3 Subgraph ID.
pub const BASE_SUBGRAPH_ID_ENV: &str = "BASE_UNISWAP_V3_SUBGRAPH_ID";

/// GraphQL document for Subgraph indexing metadata.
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
