use crate::config::ethereum_rpc_url;
use alloy::providers::{Provider, ProviderBuilder};

pub fn ethereum_provider() -> impl Provider {
    let rpc_url = ethereum_rpc_url()
        .parse()
        .expect("Invalid ETHEREUM_RPC_URL");
    ProviderBuilder::new().connect_http(rpc_url)
}

pub fn ethereum_chain_id() -> u64 {
    1
}
