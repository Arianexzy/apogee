//! Uniswap V3 Subgraph adapter for pool discovery and swap-level history.
//!
//! Responsibilities:
//! - resolve a chain-specific Subgraph descriptor (Base, Ethereum, Arbitrum, BNB)
//! - compute the indexed hourly lookback window from Subgraph time
//! - paginate block-pinned `poolHourDatas` queries
//! - paginate block-pinned per-pool `swaps` queries
//! - normalize wire responses into [`PoolHourRecord`] / [`PoolSwapRecord`]
//!
//! This module does **not** apply screening policy filters or compute fee APR —
//! those belong to [`crate::screening`].

mod descriptor;
mod fetch;
mod parse;
mod swaps;
mod types;
mod window;
mod wire;

pub use descriptor::{
    SubgraphDescriptor, uniswap_v3_descriptor, uniswap_v3_descriptor_with_override,
};
pub use fetch::fetch_pool_hours;
pub use swaps::fetch_pool_swaps;
pub use types::{PoolHourRecord, PoolSwapRecord};
pub use window::hourly_window;
