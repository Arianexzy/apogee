//! Provider-independent pool discovery types, pure metrics, and orchestration.
//!
//! Analytical `f64` fields are for presentation and ranking only; they must not
//! feed transaction builders.

pub mod filter;
pub mod flow;
pub mod metrics;
pub mod policy;
pub mod service;
pub mod types;

pub use filter::filter_snapshots;
pub use flow::{
    MARKOUT_HORIZON_5M_SECS, MARKOUT_HORIZON_30M_SECS, MARKOUT_HORIZON_60M_SECS,
    compute_flow_composition,
};
pub use metrics::{PoolSortBy, aggregate_pool_hours, sort_pool_snapshots};
pub use policy::{
    DEFAULT_POLICY_PATH, EffectiveRun, RESEARCH_CHAIN_SPELLINGS, ScreeningPolicy,
    resolve_effective_run,
};
pub use service::{
    DiscoveryRequest, check_subgraph_freshness, discover_pools, discover_pools_on_chain,
    merge_and_rank_snapshots, merge_and_rank_snapshots_with_errors, resolve_rpc_head,
};
pub use types::{
    ChainDiscoveryError, DexProtocol, FlowCompositionMetrics, HorizonMarkout, PoolDiscoveryReport,
    PoolKey, PoolMarketSnapshot, PoolWindowMetrics, SourceMetadata, TokenMetadata,
};
