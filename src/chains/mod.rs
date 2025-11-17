use alloy::{
    network::AnyNetwork,
    providers::{Provider, ProviderBuilder},
    transports::http::reqwest::Url,
};
use eyre::Result;
use op_alloy_network::Optimism;

pub mod addresses;
pub mod anvil;
pub mod base;
pub mod traits;

pub use traits::{Chain, SupportedChain};

pub async fn base_network_provider(url: Url) -> Result<impl Provider<Optimism>> {
    op_stack_provider(url).await
}

async fn any_network_provider(url: Url) -> Result<impl Provider<AnyNetwork>> {
    Ok(ProviderBuilder::new_with_network::<AnyNetwork>().connect_http(url))
}

async fn op_stack_provider(url: Url) -> Result<impl Provider<Optimism>> {
    Ok(ProviderBuilder::new_with_network::<Optimism>().connect_http(url))
}
