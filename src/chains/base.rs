use std::time::Duration;

use alloy::{
    network::EthereumWallet,
    providers::{Provider, ProviderBuilder},
};
use op_alloy::network::Optimism;

use crate::{
    chains::{
        Chain, ChainMetadata, ChainName, ReceiptPolicy,
        addresses::{
            BASE_NONFUNGIBLE_POSITION_MANAGER, BASE_USDC_ADDRESS, BASE_WETH_ADDRESS,
            OKX_NATIVE_TOKEN_ADDRESS,
        },
    },
    config::app::Signer,
};

const METADATA: ChainMetadata = ChainMetadata {
    name: ChainName::Base,
    id: 8_453,
    reference_assets: &[
        BASE_USDC_ADDRESS,
        BASE_WETH_ADDRESS,
        OKX_NATIVE_TOKEN_ADDRESS,
    ],
    settlement_token: BASE_USDC_ADDRESS,
    native_token: OKX_NATIVE_TOKEN_ADDRESS,
    nfpm: BASE_NONFUNGIBLE_POSITION_MANAGER,
    coingecko_platform: "base",
    receipt_policy: ReceiptPolicy {
        confirmations: 1,
        timeout: Duration::from_secs(60),
    },
};

#[derive(Debug, Clone)]
pub struct BaseNetwork {
    http_rpc_url: reqwest::Url,
}

impl BaseNetwork {
    pub fn from_env() -> eyre::Result<Self> {
        Ok(Self {
            http_rpc_url: ChainName::Base.rpc_url()?,
        })
    }
}

impl Chain for BaseNetwork {
    type Network = Optimism;

    fn metadata(&self) -> &'static ChainMetadata {
        &METADATA
    }

    fn http_rpc_url(&self) -> &reqwest::Url {
        &self.http_rpc_url
    }

    fn http_provider(self) -> impl Provider<Self::Network> {
        ProviderBuilder::new_with_network::<Self::Network>().connect_http(self.http_rpc_url.clone())
    }

    fn write_provider(self, signer: Signer) -> impl Provider<Self::Network> {
        ProviderBuilder::new_with_network::<Self::Network>()
            .wallet(EthereumWallet::from(signer))
            .connect_http(self.http_rpc_url.clone())
    }
}
