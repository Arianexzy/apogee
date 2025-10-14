use crate::dex::base::addresses::STABLE_COINS;
use alloy::{
    primitives::{Address, Log, aliases::I24},
    providers::PendingTransactionBuilder,
    sol_types::SolEvent,
};
use eyre::{Result, eyre};
use op_alloy_network::Optimism;
use serde::Deserialize;
use std::any::type_name;

pub async fn process_transaction<T>(
    pending_tx: PendingTransactionBuilder<Optimism>,
) -> Result<(String, u64, bool, Log<T>)>
where
    T: SolEvent + for<'de> Deserialize<'de> + 'static,
{
    let receipt = pending_tx
        .with_required_confirmations(2)
        .get_receipt()
        .await?;

    let success = receipt.inner.inner.status();
    let tx_hash = format!("{:?}", receipt.inner.transaction_hash);
    let gas_used = receipt.inner.gas_used;
    println!("Tx Hash: {} (Success: {})", tx_hash, success);

    if !success {
        return Err(eyre!("Transaction reverted with gas used: {}", gas_used));
    }

    let maybe_log = receipt.inner.decoded_log::<T>();
    let event_name = type_name::<T>().split("::").last().unwrap_or("Unknown");
    let log = maybe_log.ok_or_else(|| eyre!("{} log event not emitted", event_name))?;

    Ok((tx_hash, gas_used, success, log))
}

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

pub fn update_trailing_stop_loss(
    is_shitcoin_token0: bool,
    current_tick: I24,
    stop_loss: &mut I24,
    tick_lower: I24,
    tick_upper: I24,
    tick_mid: I24,
) {
    if is_shitcoin_token0 {
        // Move stop loss up
        if current_tick >= tick_upper && tick_mid > *stop_loss {
            *stop_loss = tick_mid;
            println!("Updated stop loss to: {stop_loss}");
        }
    } else {
        // Move stop loss down
        if current_tick <= tick_lower && tick_mid < *stop_loss {
            *stop_loss = tick_mid;
            println!("Updated stop loss to: {stop_loss}");
        }
    }
}
