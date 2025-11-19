use crate::config::APP_CONFIG;
use alloy::primitives::{Address, U256, aliases::I24};
use alloy::{
    providers::{Provider, ProviderBuilder, RootProvider, WsConnect},
    transports::http::reqwest::Url,
};
use alloy_network::{AnyNetwork, EthereumWallet};
use eyre::{Result, eyre};

pub fn convert_string_address_to_alloy_address(address: String) -> Result<Address> {
    validate_address(&address)
}

fn validate_address(addr_str: &str) -> Result<Address> {
    addr_str
        .parse::<Address>()
        .map_err(|e| eyre!("Invalid address: {}", e))
}

pub fn deadline() -> U256 {
    U256::from(chrono::Utc::now().timestamp() + 60) // 1min deadline
}

pub fn determine_shitcoin(stable_coins: &[Address], token0: Address, token1: Address) -> Address {
    if stable_coins.contains(&token0) {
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

pub async fn write_provider(http_rpc_url: Url) -> Result<impl Provider<AnyNetwork>> {
    let signer = &APP_CONFIG.signer;
    let wallet = EthereumWallet::from(signer);

    let provider = ProviderBuilder::new()
        .network::<AnyNetwork>()
        .wallet(wallet)
        .connect_http(http_rpc_url);
    Ok(provider)
}
