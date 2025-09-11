use alloy::{
    network::AnyNetwork,
    providers::{Provider, ProviderBuilder},
    transports::http::reqwest::Url,
};
use eyre::{Result, eyre};
use op_alloy_network::Optimism;

pub mod anvil;
pub mod base;

#[repr(u64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChainId {
    Base = 8453,
    Anvil = 31337,
}

pub async fn base_network_provider(url: Url) -> Result<impl Provider<Optimism>> {
    op_stack_provider(url).await
}

async fn any_network_provider(url: Url) -> Result<impl Provider<AnyNetwork>> {
    Ok(ProviderBuilder::new_with_network::<AnyNetwork>().connect_http(url))
}

async fn op_stack_provider(url: Url) -> Result<impl Provider<Optimism>> {
    Ok(ProviderBuilder::new_with_network::<Optimism>().connect_http(url))
}
