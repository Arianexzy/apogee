//! Provider-independent pool discovery types and (later) pure metrics/service logic.
//!
//! Analytical `f64` fields are for presentation only and must not feed transaction builders.

pub mod types;

pub use types::{
    DexProtocol, PoolDiscoveryReport, PoolKey, PoolMarketSnapshot, PoolWindowMetrics,
    SourceMetadata, TokenMetadata,
};
