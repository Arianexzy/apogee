use alloy::primitives::{Address, aliases::U160};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::chains::ChainName;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DexProtocol {
    UniswapV3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct PoolKey {
    pub chain: ChainName,
    pub protocol: DexProtocol,
    pub address: Address,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TokenMetadata {
    pub address: Address,
    pub symbol: String,
    pub decimals: u8,
}

/// Window-level market metrics for one pool (analytical only).
#[derive(Debug, Clone, Serialize)]
pub struct PoolWindowMetrics {
    /// Inclusive start of the indexed hourly lookback window (UTC).
    pub window_start: DateTime<Utc>,
    /// Start of the current partial hour at the Subgraph tip (UTC).
    pub window_end: DateTime<Utc>,
    /// Latest TVL in the window (from the newest hourly row).
    pub tvl_usd: f64,
    /// Sum of hourly volume over the window.
    pub volume_usd: f64,
    /// Sum of hourly fees over the window.
    pub fees_usd: f64,
    /// Sum of hourly transaction counts over the window.
    pub transaction_count: u64,
    /// `volume_usd / tvl_usd`, or `None` when TVL is not positive.
    pub volume_tvl_ratio: Option<f64>,
    /// Window `fees_usd / tvl_usd` (non-annualized fee intensity), or `None` when TVL ≤ 0.
    pub fees_tvl_ratio: Option<f64>,
    /// Crude fee/TVL annualization for ranking — **not** expected LP return
    /// (excludes IL, LVR, range, gas, slippage, taxes). `None` when TVL ≤ 0.
    pub gross_fee_apr_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PoolMarketSnapshot {
    pub key: PoolKey,
    pub created_at: DateTime<Utc>,
    pub token0: TokenMetadata,
    pub token1: TokenMetadata,
    pub fee_tier_ppm: u32,
    pub tick: i32,
    pub sqrt_price_x96: U160,
    pub liquidity: u128,
    pub metrics: PoolWindowMetrics,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceMetadata {
    /// Chain this Subgraph / RPC head pair describes.
    pub chain: ChainName,
    pub provider: String,
    pub subgraph_id: String,
    pub deployment: String,
    pub indexed_block: u64,
    pub indexed_at: DateTime<Utc>,
    pub rpc_head_block: u64,
}

/// Per-chain failure captured during multi-chain discovery (partial success).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ChainDiscoveryError {
    pub chain: ChainName,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PoolDiscoveryReport {
    /// One entry per chain that completed discovery (single-chain: length 1).
    pub sources: Vec<SourceMetadata>,
    pub pools: Vec<PoolMarketSnapshot>,
    /// Chains that failed when multiple were requested (empty on full success).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ChainDiscoveryError>,
}

#[cfg(test)]
mod tests {
    use alloy::primitives::address;
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    fn sample_token(symbol: &str, decimals: u8) -> TokenMetadata {
        TokenMetadata {
            address: address!("0x0000000000000000000000000000000000000001"),
            symbol: symbol.to_string(),
            decimals,
        }
    }

    #[test]
    fn pool_keys_distinguish_identical_addresses_on_different_chains() {
        let address = address!("0x00000000000000000000000000000000000000aa");
        let base = PoolKey {
            chain: ChainName::Base,
            protocol: DexProtocol::UniswapV3,
            address,
        };
        let ethereum = PoolKey {
            chain: ChainName::Ethereum,
            protocol: DexProtocol::UniswapV3,
            address,
        };
        assert_ne!(base, ethereum);
    }

    #[test]
    fn token_and_pool_serialization_uses_snake_case_field_names() {
        let created_at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        let window_start = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let window_end = Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap();
        let snapshot = PoolMarketSnapshot {
            key: PoolKey {
                chain: ChainName::Base,
                protocol: DexProtocol::UniswapV3,
                address: address!("0x00000000000000000000000000000000000000bb"),
            },
            created_at,
            token0: sample_token("USDC", 6),
            token1: sample_token("WETH", 18),
            fee_tier_ppm: 3_000,
            tick: -100,
            sqrt_price_x96: U160::from(1_u64),
            liquidity: 42,
            metrics: PoolWindowMetrics {
                window_start,
                window_end,
                tvl_usd: 1_000.0,
                volume_usd: 250.0,
                fees_usd: 1.5,
                transaction_count: 9,
                volume_tvl_ratio: Some(0.25),
                fees_tvl_ratio: Some(0.0015),
                gross_fee_apr_percent: Some(54.75),
            },
        };

        let value = serde_json::to_value(&snapshot).expect("serialize snapshot");
        assert_eq!(value["key"]["chain"], json!("base"));
        assert_eq!(value["key"]["protocol"], json!("uniswap_v3"));
        assert_eq!(value["token0"]["symbol"], json!("USDC"));
        assert_eq!(value["token0"]["decimals"], json!(6));
        assert_eq!(value["token1"]["symbol"], json!("WETH"));
        assert_eq!(value["fee_tier_ppm"], json!(3_000));
        assert_eq!(value["metrics"]["tvl_usd"], json!(1_000.0));
        assert_eq!(value["metrics"]["volume_tvl_ratio"], json!(0.25));
        assert_eq!(value["metrics"]["fees_tvl_ratio"], json!(0.0015));
        assert_eq!(value["metrics"]["gross_fee_apr_percent"], json!(54.75));
        assert_eq!(value["metrics"]["transaction_count"], json!(9));
        assert!(value.get("feeTier").is_none());
        assert!(value["metrics"].get("grossFeeAprPercent").is_none());
    }
}
