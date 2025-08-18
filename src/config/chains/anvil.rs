use alloy::{
    providers::{Provider, ProviderBuilder},
    transports::http::reqwest::Url,
};
use eyre::Result;
use std::env;

#[derive(Debug, Clone)]
pub struct AnvilNetwork {
    pub chain_id: String,
    pub rpc_url: Url,
    pub fork_url: Option<Url>,
}

impl AnvilNetwork {
    pub fn from_env() -> Result<Self> {
        let chain_id =
            env::var("ANVIL_CHAIN_ID").map_err(|_| eyre::eyre!("ANVIL_CHAIN_ID is not set"))?;

        let rpc_url = env::var("ANVIL_RPC_URL")
            .map_err(|_| eyre::eyre!("ANVIL_RPC_URL is not set"))?
            .parse()
            .map_err(|_| eyre::eyre!("Invalid ANVIL_RPC_URL"))?;

        let fork_url = env::var("ANVIL_FORK_URL")
            .ok()
            .and_then(|url| url.parse().ok());

        Ok(Self {
            chain_id,
            rpc_url,
            fork_url,
        })
    }

    pub fn rpc_url_string(&self) -> String {
        self.rpc_url.to_string()
    }

    pub fn http_provider(&self) -> Result<impl Provider> {
        Ok(ProviderBuilder::new().connect_http(self.rpc_url.clone()))
    }

    pub fn chain_id_u64(&self) -> Result<u64> {
        self.chain_id
            .parse()
            .map_err(|_| eyre::eyre!("Invalid anvil chain ID: {}", self.chain_id))
    }

    pub fn is_forked(&self) -> bool {
        self.fork_url.is_some()
    }
}
