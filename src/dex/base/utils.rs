use crate::dex::base::addresses::STABLE_COINS;
use alloy::{
    primitives::{Address, Log},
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
