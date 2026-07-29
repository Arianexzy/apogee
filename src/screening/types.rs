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
    /// Flow-composition metrics from swap-level enrichment (`None` until enriched).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<FlowCompositionMetrics>,
    /// Window net-edge rate: `(fees_usd + markout_30m.pnl_usd) / tvl_usd` (Stage 4).
    /// `None` until 30m composition markout is available and TVL is positive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net_edge_rate: Option<f64>,
}

/// Size-weighted markout at one horizon (Stages 1–3 of the plan formula).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HorizonMarkout {
    /// Size-weighted sum of per-swap fractional markout × USD size (Stage 3).
    /// Positive ⇒ LP gained on average; negative ⇒ adverse selection.
    pub pnl_usd: f64,
    /// Size-weighted average markout in ticks (diagnostic / hour buckets).
    pub ticks_avg: f64,
    /// Number of swaps that contributed (had a strictly later horizon print).
    pub scored_swaps: u64,
}

/// Pure flow-composition metrics for one pool window (Select enrichment).
///
/// Every field is `Option` / sparse so unavailability is never silent zero (R8).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FlowCompositionMetrics {
    /// 5-minute size-weighted markout, or `None` if unscorable.
    pub markout_5m: Option<HorizonMarkout>,
    /// 30-minute size-weighted markout (feeds net edge in U3).
    pub markout_30m: Option<HorizonMarkout>,
    /// 60-minute size-weighted markout, or `None` if unscorable.
    pub markout_60m: Option<HorizonMarkout>,
    /// `|net directional USD| / total USD` in `[0, 1]`, or `None` if total size is 0.
    pub flow_imbalance: Option<f64>,
    /// Distinct initiating addresses in the window.
    pub distinct_origin_count: Option<u64>,
    /// Swaps per distinct origin (total swaps / distinct count).
    pub swaps_per_origin: Option<f64>,
    /// Share of window USD volume from the single most active origin (`[0, 1]`).
    pub top_origin_volume_share: Option<f64>,
    /// 30m `pnl_usd` markout by UTC hour-of-day of the swap; `None` if no scored swaps that hour.
    pub markout_pnl_usd_by_hour_utc: [Option<f64>; 24],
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

/// Swap-enrichment counters for one discovery run (operator notes / tests).
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct EnrichmentSummary {
    /// Pools selected for swap fetch (after band/cap; Base only).
    pub attempted: u32,
    /// Pools that received composition metrics successfully.
    pub succeeded: u32,
    /// Survivors not selected because enrichment_cap was hit.
    pub skipped_cap: u32,
    /// Survivors skipped because chain is not Base (v1).
    pub skipped_non_base: u32,
    /// Selected pools whose swap fetch failed (degraded to unavailable metrics).
    pub fetch_failures: u32,
}

impl EnrichmentSummary {
    /// Sum counters from another chain's enrichment (multi-chain merge).
    pub fn merge(&mut self, other: &Self) {
        self.attempted = self.attempted.saturating_add(other.attempted);
        self.succeeded = self.succeeded.saturating_add(other.succeeded);
        self.skipped_cap = self.skipped_cap.saturating_add(other.skipped_cap);
        self.skipped_non_base = self.skipped_non_base.saturating_add(other.skipped_non_base);
        self.fetch_failures = self.fetch_failures.saturating_add(other.fetch_failures);
    }

    /// True when the operator should see a stderr note.
    #[must_use]
    pub fn has_operator_notes(&self) -> bool {
        self.skipped_cap > 0 || self.skipped_non_base > 0 || self.fetch_failures > 0
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PoolDiscoveryReport {
    /// One entry per chain that completed discovery (single-chain: length 1).
    pub sources: Vec<SourceMetadata>,
    pub pools: Vec<PoolMarketSnapshot>,
    /// Chains that failed when multiple were requested (empty on full success).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<ChainDiscoveryError>,
    /// Swap enrichment notes for this report (single-chain discovery sets this;
    /// multi-chain merge may leave `None` or sum notes at the CLI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrichment: Option<EnrichmentSummary>,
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
                composition: None,
                net_edge_rate: None,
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
