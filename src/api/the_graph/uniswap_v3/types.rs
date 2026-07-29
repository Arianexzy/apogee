//! Provider-independent pool snapshots and swap records produced by the adapter.

use alloy::primitives::{Address, aliases::U160};

use crate::screening::{PoolKey, TokenMetadata};

/// A single hourly observation for one Uniswap V3 pool.
///
/// Values are validated and typed for downstream aggregation. USD fields are
/// analytical (`f64`) and must not be fed into transaction builders.
#[derive(Debug, Clone)]
pub struct PoolHourRecord {
    /// Chain, protocol, and pool contract address.
    pub key: PoolKey,
    /// Subgraph entity id for this hour (used as pagination cursor source).
    pub entity_id: String,
    /// Hour bucket start as Unix seconds (`periodStartUnix`).
    pub period_start_unix: i64,
    /// Pool creation time as Unix seconds.
    pub created_at_unix: i64,
    /// Token at the pool's `token0` slot (ordering is pool-native, not stable-first).
    pub token0: TokenMetadata,
    /// Token at the pool's `token1` slot.
    pub token1: TokenMetadata,
    /// Pool fee tier in parts-per-million (e.g. `3000` = 0.30%).
    pub fee_tier_ppm: u32,
    /// Tick at the end of the hour bucket.
    pub tick: i32,
    /// Sqrt price (Q64.96) at the end of the hour bucket.
    ///
    /// Canonical mid price for this pool. Token-denominated prices
    /// (`token0Price` / `token1Price` on the Subgraph) are not stored: the public
    /// snapshot model uses `sqrt_price_x96`, and human prices can be derived via
    /// existing tick/sqrt math when a presentation layer needs them.
    pub sqrt_price_x96: U160,
    /// In-range liquidity at the end of the hour bucket.
    pub liquidity: u128,
    /// Pool TVL in USD at the end of the hour (analytical).
    pub tvl_usd: f64,
    /// Swap volume in USD during the hour (analytical).
    pub volume_usd: f64,
    /// Fees accrued in USD during the hour (analytical).
    pub fees_usd: f64,
    /// Number of swaps (and related txs) counted in the hour.
    pub transaction_count: u64,
}

/// One Uniswap V3 swap from the Subgraph, normalized for flow metrics.
///
/// USD and signed amounts are analytical (`f64`) and must not feed transaction
/// builders. Taker direction is fixed at parse time from the pool balance delta
/// `amount0` (Uniswap V3: positive `amount0` ⇒ pool received token0 ⇒ tick down).
#[derive(Debug, Clone)]
pub struct PoolSwapRecord {
    /// Subgraph entity id (pagination cursor source; not time-ordered).
    pub entity_id: String,
    /// Pool contract address this swap belongs to.
    pub pool: Address,
    /// Swap timestamp as Unix seconds.
    pub timestamp_unix: i64,
    /// Post-swap pool tick.
    pub tick: i32,
    /// Swap size in USD (analytical; used for size weighting).
    /// Always strictly positive after parse — non-positive rows are rejected.
    pub amount_usd: f64,
    /// Token0 balance delta for the pool (sign drives taker direction).
    pub amount0: f64,
    /// Token1 balance delta for the pool.
    pub amount1: f64,
    /// Initiating EOA (`origin` on the Subgraph swap entity).
    pub origin: Address,
    /// Log index within the transaction (sequence within a block).
    pub log_index: u64,
    /// Taker direction for markout: `+1` when the swap pushed tick **up**,
    /// `-1` when **down**. Derived from `amount0` (positive ⇒ down).
    pub taker_direction: i8,
}
