use crate::config::{app::AppConfig, chains::base_network_provider};
use alloy::{
    providers::{Provider, ProviderBuilder, WsConnect},
    transports::http::reqwest::Url,
};
use alloy_transport::TransportError;
use eyre::Result;
use op_alloy_network::{EthereumWallet, Optimism};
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

    fn get_rpc_url(&self) -> Url {
        self.http_rpc_url.clone()
    }

    pub async fn http_provider(&self) -> Result<impl Provider<Optimism>> {
        base_network_provider(self.get_rpc_url()).await
    }

    pub async fn write_provider(&self) -> Result<impl Provider<Optimism> + use<>> {
        let app = AppConfig::new()?;
        let signer = app.signer;
        let wallet = EthereumWallet::from(signer);
        
        let provider = ProviderBuilder::new_with_network::<Optimism>()
            .wallet(wallet)
            .connect_http(self.http_rpc_url.clone());
        Ok(provider)
    }

    pub async fn ws_provider(&self) -> Result<impl Provider, TransportError> {
        let ws = WsConnect::new(self.wss_rpc_url.clone());
        Ok(ProviderBuilder::new()
            // .network::<Optimism>()
            .connect_ws(ws)
            .await?)
    }
}
