//! Provider-independent pool discovery types, pure metrics, and orchestration.
//!
//! Analytical `f64` fields are for presentation and ranking only; they must not
//! feed transaction builders.

pub mod metrics;
pub mod service;
pub mod types;

pub use metrics::aggregate_pool_hours;
pub use service::{
    DiscoveryRequest, check_subgraph_freshness, discover_pools, discover_pools_on_chain,
    resolve_rpc_head,
};
pub use types::{
    DexProtocol, PoolDiscoveryReport, PoolKey, PoolMarketSnapshot, PoolWindowMetrics,
    SourceMetadata, TokenMetadata,
};
