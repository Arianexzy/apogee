use crate::config::base_rpc_url;
use alloy::{
    providers::{Provider, ProviderBuilder},
    sol,
};

pub fn base_provider() -> impl Provider {
    let rpc_url = base_rpc_url().parse().expect("Invalid BASE_RPC_URL");
    ProviderBuilder::new().connect_http(rpc_url)
}
