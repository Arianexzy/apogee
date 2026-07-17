/// Default Alloy keystore basename under `keystore/` when `APOGEE_KEYSTORE_NAME` is unset.
pub const DEFAULT_KEYSTORE_NAME: &str = "apogee";

/// Default swap / mint slippage in basis points (50 = 0.50%).
pub const DEFAULT_SLIPPAGE_BPS: u16 = 50;

/// Maximum allowed slippage in basis points (500 = 5.00%).
pub const MAX_SLIPPAGE_BPS: u16 = 500;

/// Default OKX DEX API base URL when `OKX_BASE_URL` is unset.
pub const DEFAULT_OKX_BASE_URL: &str = "https://web3.okx.com/api/v6/";

/// Default The Graph decentralized network gateway prefix when `THE_GRAPH_GATEWAY_URL` is unset.
///
/// Must end with `/` so subgraph IDs can be joined as a single path segment.
pub const DEFAULT_THE_GRAPH_GATEWAY_URL: &str = "https://gateway.thegraph.com/api/subgraphs/id/";
