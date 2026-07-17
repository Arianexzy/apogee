//! Provider-independent pool discovery types and pure market metrics.
//!
//! Analytical `f64` fields are for presentation and ranking only; they must not
//! feed transaction builders.

pub mod metrics;
pub mod types;

pub use metrics::aggregate_pool_hours;
pub use types::{
    DexProtocol, PoolDiscoveryReport, PoolKey, PoolMarketSnapshot, PoolWindowMetrics,
    SourceMetadata, TokenMetadata,
};
