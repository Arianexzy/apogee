use crate::cli::commands::keystore::KeystoreService;
use crate::utils::helpers::convert_string_address_to_alloy_address;
use alloy::{
    primitives::Address,
    providers::{Provider, ProviderBuilder, WsConnect},
    transports::http::reqwest::Url,
};
use alloy_transport::TransportError;
use eyre::Result;
use std::env;

pub fn load_env() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();
}

pub fn get_apogee_wallet_address() -> Address {
    let wallet_address =
        env::var("APOGEE_WALLET_ADDRESS").expect("APOGEE_WALLET_ADDRESS is not set");
    convert_string_address_to_alloy_address(wallet_address)
}

pub fn password() -> String {
    env::var("BANANA").expect("BANANA not set in .env")
}

pub fn base_http_read_provider() -> Result<impl Provider> {
    Ok(ProviderBuilder::new().connect_http(base_http_rpc_url()))
}

pub fn base_http_write_provider() -> Result<impl Provider> {
    let keystore = KeystoreService::new()?;
    let signer = keystore.load_signer_from_env("apogee")?;
    let provider = ProviderBuilder::new()
        .wallet(signer)
        .connect_http(base_http_rpc_url());

    Ok(provider)
}

pub async fn base_wss_provider() -> Result<impl Provider, TransportError> {
    let wc_rpc_url = base_wcc_rpc_url();
    let ws = WsConnect::new(wc_rpc_url);
    Ok(ProviderBuilder::new().connect_ws(ws).await?)
}

pub fn base_chain_id() -> String {
    env::var("BASE_CHAIN_ID").expect("BASE_CHAIN_ID is not set")
}

pub fn base_http_rpc_url() -> Url {
    env::var("BASE_HTTP_RPC_URL")
        .expect("BASE_HTTP_RPC_URL is not set")
        .parse()
        .expect("Invalid BASE_HTTP_RPC_URL")
}

pub fn base_http_rpc_url_string() -> String {
    env::var("BASE_HTTP_RPC_URL").expect("BASE_HTTP_RPC_URL is not set")
}

pub fn base_wcc_rpc_url() -> Url {
    env::var("BASE_WSS_RPC_URL")
        .expect("BASE_WSS_RPC_URL is not set")
        .parse()
        .expect("Invalid BASE_WCC_RPC_URL")
}

// Anvil Config
pub fn anvil_rpc_url() -> Url {
    env::var("ANVIL_RPC_URL")
        .expect("ANVIL_RPC_URL is not set")
        .parse()
        .expect("Invalid ANVIL_RPC_URL")
}

pub fn anvil_rpc_url_string() -> String {
    env::var("ANVIL_RPC_URL").expect("ANVIL_RPC_URL is not set")
}

pub fn anvil_chain_id() -> String {
  env::var("ANVIL_CHAIN_ID").expect("BASE_CHAIN_ID is not set")
}
