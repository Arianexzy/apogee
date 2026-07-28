use alloy::primitives::{
    Address, B256, U256,
    aliases::{I24, U24, U160},
};

use crate::chains::receipt::TransactionOutcome;

#[derive(Debug, Clone, PartialEq)]
pub struct OpenPositionParams {
    pub token0: Address,
    pub token1: Address,
    pub pool_address: Address,
    pub price_lower: f64,
    pub price_upper: f64,
    pub amount0_desired: String,
    pub amount1_desired: String,
    pub amount0_min: U256,
    pub amount1_min: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawMintParams {
    pub token0: Address,
    pub token1: Address,
    pub fee: U24,
    pub tick_lower: I24,
    pub tick_upper: I24,
    pub amount0_desired: U256,
    pub amount1_desired: U256,
    pub amount0_min: U256,
    pub amount1_min: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionSnapshot {
    pub token_id: U256,
    pub token0: Address,
    pub token1: Address,
    pub fee: U24,
    pub tick_lower: I24,
    pub tick_upper: I24,
    pub liquidity: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolSnapshot {
    pub address: Address,
    pub token0: Address,
    pub token1: Address,
    pub tick: I24,
    pub sqrt_price_x96: U160,
    pub fee: U24,
    pub liquidity: u128,
    pub tick_spacing: I24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MintOutcome {
    pub transaction: TransactionOutcome,
    pub token_id: U256,
    pub liquidity: u128,
    pub amount0: U256,
    pub amount1: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecreaseOutcome {
    pub transaction: Option<TransactionOutcome>,
    pub amount0: U256,
    pub amount1: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollectOutcome {
    pub transaction: TransactionOutcome,
    pub amount0: U256,
    pub amount1: U256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseOutcome {
    pub token_id: U256,
    pub burned: TransactionOutcome,
    pub swap_hash: Option<B256>,
    pub collected: CollectOutcome,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeeEstimate {
    pub token0: Address,
    pub token1: Address,
    pub amount0: String,
    pub amount1: String,
    pub token0_price_usd: Option<f64>,
    pub token1_price_usd: Option<f64>,
    pub total_usd: Option<f64>,
}
