//! Uniswap V3 Subgraph adapter for pool discovery.
//!
//! Responsibilities:
//! - resolve a chain-specific Subgraph descriptor (Base in v1)
//! - compute the indexed hourly lookback window from Subgraph time
//! - paginate block-pinned `poolHourDatas` queries
//! - normalize wire responses into [`PoolHourRecord`] values for aggregation
//!
//! This module does **not** apply strategy filters (reference pairs, min TVL,
//! security checks) or compute fee APR — those belong to later screening stages.

mod descriptor;
mod fetch;
mod parse;
mod types;
mod window;
mod wire;

pub use descriptor::{
    SubgraphDescriptor, uniswap_v3_descriptor, uniswap_v3_descriptor_with_override,
};
pub use fetch::fetch_pool_hours;
pub use types::PoolHourRecord;
pub use window::hourly_window;
