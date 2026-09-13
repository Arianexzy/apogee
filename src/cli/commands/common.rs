use std::sync::Arc;

use alloy::{network::Network, providers::Provider};
use clap::Args;
use eyre::Result;

use crate::{
    chains::{Chain, ChainName, receipt::DecodableReceipt, validate_provider_chain},
    config::{
        app::{SlippageBps, WalletConfig},
        okx::OkxConfig,
    },
    dex::uniswap_v3::position_manager::PositionManager,
};

#[derive(Debug, Clone, Copy, Args)]
pub struct ChainArgs {
    #[arg(long, value_enum)]
    pub(crate) chain: ChainName,
}

#[derive(Clone, Copy)]
pub(crate) enum OkxRequirement {
    None,
    Optional,
    Required,
}

pub(crate) async fn create_manager<C>(
    chain: C,
    okx_requirement: OkxRequirement,
) -> Result<PositionManager<C, impl Provider<C::Network>>>
where
    C: Chain,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    let wallet = WalletConfig::from_env()?;
    let provider = Arc::new(chain.clone().write_provider(wallet.signer));
    validate_provider_chain(&chain, &*provider).await?;
    let okx = match okx_requirement {
        OkxRequirement::None => None,
        OkxRequirement::Optional => OkxConfig::from_env_if_configured()?,
        OkxRequirement::Required => Some(OkxConfig::from_env()?),
    };
    PositionManager::new(
        chain,
        provider,
        wallet.address,
        SlippageBps::from_env()?,
        okx,
    )
}
