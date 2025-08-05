use crate::cli::commands::keystore::KeystoreService;
use alloy::{
    primitives::{Address, address},
    providers::{Provider, ProviderBuilder, WsConnect},
    transports::http::reqwest::Url,
};
use alloy_transport::TransportError;
use eyre::Result;
use std::env;

pub fn get_apogee_wallet_address() -> Address {
    let wallet_address =
        env::var("APOGEE_WALLET_ADDRESS").expect("APOGEE_WALLET_ADDRESS is not set");
    Address::parse_checksummed(wallet_address, None).expect("valid checksum")
}

pub fn load_env() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();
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

pub fn password() -> String {
    env::var("PASSWORD").expect("PASSWORD not set in .env")
}

pub fn base_http_rpc_url() -> Url {
    env::var("BASE_HTTP_RPC_URL")
        .expect("BASE_HTTP_RPC_URL is not set")
        .parse()
        .expect("Invalid BASE_HTTP_RPC_URL")
}

pub fn base_http_rpc_url_as_str() -> String {
    env::var("BASE_HTTP_RPC_URL").expect("BASE_HTTP_RPC_URL is not set")
}

pub fn base_wcc_rpc_url() -> Url {
    env::var("BASE_WSS_RPC_URL")
        .expect("BASE_WSS_RPC_URL is not set")
        .parse()
        .expect("Invalid BASE_WCC_RPC_URL")
}
