use crate::cli::commands::keystore::KeystoreService;
use alloy::{
    providers::{Provider, ProviderBuilder, WsConnect},
    transports::http::reqwest::Url,
};
use alloy_transport::TransportError;
use eyre::Result;
use std::env;

#[derive(Debug, Clone)]
pub struct BaseNetwork {
    pub chain_id: String,
    pub http_rpc_url: Url,
    pub wss_rpc_url: Url,
}

impl BaseNetwork {
    pub fn from_env() -> Self {
        let chain_id = env::var("BASE_CHAIN_ID").expect("BASE_CHAIN_ID is not set");

        let http_rpc_url = env::var("BASE_HTTP_RPC_URL")
            .expect("BASE_HTTP_RPC_URL is not set")
            .parse()
            .expect("Invalid BASE_HTTP_RPC_URL");

        let wss_rpc_url = env::var("BASE_WSS_RPC_URL")
            .expect("BASE_WSS_RPC_URL is not set")
            .parse()
            .expect("Invalid BASE_WCC_RPC_URL");

        Self {
            chain_id,
            http_rpc_url,
            wss_rpc_url,
        }
    }

    pub fn http_provider(&self) -> Result<impl Provider> {
        Ok(ProviderBuilder::new().connect_http(self.http_rpc_url.clone()))
    }

    pub fn write_provider(&self) -> Result<impl Provider> {
        let keystore = KeystoreService::new()?;
        let signer = keystore.load_signer_from_env("apogee")?;
        let provider = ProviderBuilder::new()
            .wallet(signer)
            .connect_http(self.http_rpc_url.clone());
        Ok(provider)
    }

    pub async fn ws_provider(&self) -> Result<impl Provider, TransportError> {
        let ws = WsConnect::new(self.wss_rpc_url.clone());
        Ok(ProviderBuilder::new().connect_ws(ws).await?)
    }

    pub fn chain_id_u64(&self) -> Result<u64> {
        self.chain_id
            .parse()
            .map_err(|_| eyre::eyre!("Invalid chain ID: {}", self.chain_id))
    }
}
