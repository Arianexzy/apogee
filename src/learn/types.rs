use alloy::primitives::Address;
use serde::{Deserialize, Serialize};

use crate::chains::ChainName;
use crate::dex::uniswap_v3::types::{CloseOutcome, MintOutcome, OpenPositionParams};

/// Builds the ledger identity shared by a trade's open and close events:
/// `"{chain}:{token_id}"`.
pub fn trade_id(chain: &str, token_id: &str) -> String {
    format!("{chain}:{token_id}")
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Record of a successfully opened position (R6).
///
/// Amounts are stored as decimal strings of raw integer quantities to avoid
/// float rounding and to keep the ledger free of chain-specific types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenedRecord {
    pub trade_id: String,
    pub chain: String,
    pub pool: Option<String>,
    pub token0: String,
    pub token1: String,
    pub fee_tier: Option<u32>,
    pub token_id: String,
    pub liquidity: String,
    pub amount0: String,
    pub amount1: String,
    pub price_lower: Option<f64>,
    pub price_upper: Option<f64>,
    pub tx_hash: String,
    /// Selection context, e.g. "manual" (screener linkage is deferred).
    pub source: String,
    /// RFC3339 timestamp of the record.
    pub at: String,
}

impl OpenedRecord {
    /// Builds an opened record from mint outcome + token identities without
    /// requiring full open params (strategy rebalances, raw mints).
    #[must_use]
    pub fn from_raw_mint(
        chain: ChainName,
        token0: Address,
        token1: Address,
        fee_tier: Option<u32>,
        outcome: &MintOutcome,
        source: impl Into<String>,
    ) -> Self {
        let chain = chain.to_string();
        let token_id = outcome.token_id.to_string();
        Self {
            trade_id: trade_id(&chain, &token_id),
            chain,
            pool: None,
            token0: token0.to_string(),
            token1: token1.to_string(),
            fee_tier,
            token_id,
            liquidity: outcome.liquidity.to_string(),
            amount0: outcome.amount0.to_string(),
            amount1: outcome.amount1.to_string(),
            price_lower: None,
            price_upper: None,
            tx_hash: outcome.transaction.tx_hash.to_string(),
            source: source.into(),
            at: now_rfc3339(),
        }
    }

    /// Builds an opened record from a successful mint: pool/token addresses
    /// and price range come from the operate params, actual minted amounts
    /// from the on-chain outcome (KTD7: v1 selection context is "manual").
    #[must_use]
    pub fn from_mint(
        chain: ChainName,
        params: &OpenPositionParams,
        outcome: &MintOutcome,
        fee_tier: Option<u32>,
    ) -> Self {
        let mut record = Self::from_raw_mint(
            chain,
            params.token0,
            params.token1,
            fee_tier,
            outcome,
            "manual",
        );
        record.pool = Some(params.pool_address.to_string());
        record.price_lower = Some(params.price_lower);
        record.price_upper = Some(params.price_upper);
        record
    }
}

/// Record of a successfully closed position (R7).
///
/// The v1 outcome is an "inventory delta snapshot" — raw collected token
/// amounts and transaction hashes — not tax-grade P&L: no IL or gas
/// accounting is attempted here (KTD4). Use `outcome_note` for human
/// interpretation when the numbers are incomplete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosedRecord {
    pub trade_id: String,
    pub chain: String,
    pub token_id: String,
    /// RFC3339 timestamp of the close.
    pub at: String,
    pub close_tx_hash: String,
    pub swap_tx_hash: Option<String>,
    pub collected_amount0: String,
    pub collected_amount1: String,
    pub outcome_note: Option<String>,
}

impl ClosedRecord {
    /// Builds a closed record from a successful close: the burn transaction
    /// is the close hash, and the collected amounts form the v1 "inventory
    /// delta snapshot" outcome (KTD4 — no IL/gas accounting in v1).
    #[must_use]
    pub fn from_close(chain: ChainName, outcome: &CloseOutcome) -> Self {
        let chain = chain.to_string();
        let token_id = outcome.token_id.to_string();
        Self {
            trade_id: trade_id(&chain, &token_id),
            chain,
            token_id,
            at: now_rfc3339(),
            close_tx_hash: outcome.burned.tx_hash.to_string(),
            swap_tx_hash: outcome.swap_hash.map(|hash| hash.to_string()),
            collected_amount0: outcome.collected.amount0.to_string(),
            collected_amount1: outcome.collected.amount1.to_string(),
            outcome_note: None,
        }
    }
}

/// One line in the JSONL ledger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum TradeEvent {
    Opened(OpenedRecord),
    Closed(ClosedRecord),
}

#[cfg(test)]
mod tests {
    use alloy::primitives::{Address, B256, U256};

    use super::*;
    use crate::chains::ChainName;
    use crate::chains::receipt::TransactionOutcome;
    use crate::dex::uniswap_v3::types::{
        CloseOutcome, CollectOutcome, MintOutcome, OpenPositionParams,
    };

    fn transaction(byte: u8) -> TransactionOutcome {
        TransactionOutcome {
            tx_hash: B256::repeat_byte(byte),
            gas_used: 21_000,
        }
    }

    #[test]
    fn trade_id_joins_chain_and_token_id() {
        assert_eq!(trade_id("base", "123"), "base:123");
    }

    fn sample_params() -> OpenPositionParams {
        OpenPositionParams {
            token0: Address::ZERO,
            token1: Address::repeat_byte(0x11),
            pool_address: Address::repeat_byte(0x22),
            price_lower: 2500.0,
            price_upper: 3500.0,
            amount0_desired: "0.01".to_string(),
            amount1_desired: "3.0".to_string(),
            amount0_min: U256::ZERO,
            amount1_min: U256::ZERO,
        }
    }

    fn sample_mint() -> MintOutcome {
        MintOutcome {
            transaction: transaction(0x33),
            token_id: U256::from(123),
            liquidity: 1_000_000,
            amount0: U256::from(10_000_000_000_000_000_u64),
            amount1: U256::from(3_000_000_u64),
        }
    }

    #[test]
    fn opened_record_from_mint_maps_fields() {
        let params = sample_params();
        let outcome = sample_mint();

        let record = OpenedRecord::from_mint(ChainName::Base, &params, &outcome, Some(500));

        assert_eq!(record.trade_id, "base:123");
        assert_eq!(record.chain, "base");
        assert_eq!(record.pool, Some(params.pool_address.to_string()));
        assert_eq!(record.token0, params.token0.to_string());
        assert_eq!(record.token1, params.token1.to_string());
        assert_eq!(record.fee_tier, Some(500));
        assert_eq!(record.token_id, "123");
        assert_eq!(record.liquidity, "1000000");
        assert_eq!(record.amount0, "10000000000000000");
        assert_eq!(record.amount1, "3000000");
        assert_eq!(record.price_lower, Some(2500.0));
        assert_eq!(record.price_upper, Some(3500.0));
        assert_eq!(record.tx_hash, B256::repeat_byte(0x33).to_string());
        assert_eq!(record.source, "manual");
        assert!(!record.at.is_empty());
    }

    #[test]
    fn opened_record_from_raw_mint_sets_source_without_prices() {
        let outcome = sample_mint();
        let record = OpenedRecord::from_raw_mint(
            ChainName::Base,
            Address::ZERO,
            Address::repeat_byte(0x11),
            Some(3000),
            &outcome,
            "strategy:dynamic",
        );
        assert_eq!(record.source, "strategy:dynamic");
        assert_eq!(record.pool, None);
        assert_eq!(record.price_lower, None);
        assert_eq!(record.price_upper, None);
        assert_eq!(record.fee_tier, Some(3000));
        assert_eq!(record.trade_id, "base:123");
    }

    #[test]
    fn closed_record_from_close_maps_collected_without_swap() {
        let outcome = CloseOutcome {
            token_id: U256::from(123),
            burned: transaction(0x44),
            swap_hash: None,
            collected: CollectOutcome {
                transaction: transaction(0x55),
                amount0: U256::from(1_005_000_000_000_000_u64),
                amount1: U256::from(3_015_000_u64),
            },
        };

        let record = ClosedRecord::from_close(ChainName::Base, &outcome);

        assert_eq!(record.trade_id, "base:123");
        assert_eq!(record.chain, "base");
        assert_eq!(record.token_id, "123");
        assert_eq!(record.close_tx_hash, B256::repeat_byte(0x44).to_string());
        assert_eq!(record.swap_tx_hash, None);
        assert_eq!(record.collected_amount0, "1005000000000000");
        assert_eq!(record.collected_amount1, "3015000");
        assert_eq!(record.outcome_note, None);
        assert!(!record.at.is_empty());
    }

    #[test]
    fn closed_record_from_close_maps_swap_hash_when_present() {
        let outcome = CloseOutcome {
            token_id: U256::from(123),
            burned: transaction(0x44),
            swap_hash: Some(B256::repeat_byte(0x66)),
            collected: CollectOutcome {
                transaction: transaction(0x55),
                amount0: U256::ZERO,
                amount1: U256::ZERO,
            },
        };

        let record = ClosedRecord::from_close(ChainName::Base, &outcome);

        assert_eq!(
            record.swap_tx_hash,
            Some(B256::repeat_byte(0x66).to_string())
        );
    }
}
