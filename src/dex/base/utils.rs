use crate::dex::base::addresses::STABLE_COINS;
use alloy::primitives::Address;
use alloy::primitives::aliases::I24;

pub fn determine_shitcoin(token0: Address, token1: Address) -> Address {
    if STABLE_COINS.contains(&token0) {
        token1
    } else {
        token0
    }
}

pub fn determine_stop_loss_tick(is_shitcoin_token0: bool, tick_lower: I24, tick_upper: I24) -> I24 {
    if is_shitcoin_token0 {
        tick_lower
    } else {
        tick_upper
    }
}

pub fn determine_rebalance_tick(is_shitcoin_token0: bool, tick_lower: I24, tick_upper: I24) -> I24 {
    if is_shitcoin_token0 {
        tick_upper
    } else {
        tick_lower
    }
}

pub fn should_trigger_stop_loss(
    is_shitcoin_token0: bool,
    current_tick: I24,
    stop_loss_tick: I24,
) -> bool {
    if is_shitcoin_token0 {
        current_tick <= stop_loss_tick
    } else {
        current_tick >= stop_loss_tick
    }
}

pub fn should_trigger_rebalance(
    is_shitcoin_token0: bool,
    current_tick: I24,
    rebalance_tick: I24,
) -> bool {
    if is_shitcoin_token0 {
        current_tick >= rebalance_tick
    } else {
        current_tick <= rebalance_tick
    }
}
