use crate::utils::signer;
use alloy::primitives::Address;

#[derive(Default)]
pub struct SwapManager {
    token0: Address,
    token1: Address,
    swap_token0_amount: String,
    slippage: String,
}

impl SwapManager {}
