//! Clients and adapters for The Graph decentralized network.
//!
//! - [`client`] — authenticated GraphQL transport and `_meta` health checks
//! - [`uniswap_v3`] — Uniswap V3 Subgraph descriptors, hourly pools, and swaps
//! - [`constants`] — timeouts, pagination limits, and GraphQL documents
//!
//! Research / discovery paths load credentials lazily; help, risk, and keystore
//! commands never require The Graph configuration.

pub mod client;
pub mod constants;
pub mod uniswap_v3;

pub use constants::DEFAULT_BASE_UNISWAP_V3_SUBGRAPH_ID;
pub use uniswap_v3::{
    PoolHourRecord, PoolSwapRecord, SubgraphDescriptor, fetch_pool_hours, fetch_pool_swaps,
    hourly_window, uniswap_v3_descriptor,
};
