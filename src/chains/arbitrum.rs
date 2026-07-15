use std::time::Duration;

use alloy::{
    network::{Ethereum, EthereumWallet},
    providers::{Provider, ProviderBuilder},
};

use crate::{
    chains::{
        Chain, ChainMetadata, ChainName, ReceiptPolicy,
        addresses::{
            ARBITRUM_NONFUNGIBLE_POSITION_MANAGER, ARBITRUM_USDC_ADDRESS, ARBITRUM_WETH_ADDRESS,
            OKX_NATIVE_TOKEN_ADDRESS,
        },
    },
    config::app::Signer,
};

const METADATA: ChainMetadata = ChainMetadata {
    name: ChainName::Arbitrum,
    id: 42_161,
    reference_assets: &[
        ARBITRUM_USDC_ADDRESS,
        ARBITRUM_WETH_ADDRESS,
        OKX_NATIVE_TOKEN_ADDRESS,
    ],
    settlement_token: ARBITRUM_USDC_ADDRESS,
    native_token: OKX_NATIVE_TOKEN_ADDRESS,
    nfpm: ARBITRUM_NONFUNGIBLE_POSITION_MANAGER,
    coingecko_platform: "arbitrum-one",
    receipt_policy: ReceiptPolicy {
        confirmations: 2,
        timeout: Duration::from_secs(120),
    },
};

#[derive(Debug, Clone)]
pub struct ArbitrumNetwork {
    http_rpc_url: reqwest::Url,
}

impl ArbitrumNetwork {
    pub fn from_env() -> eyre::Result<Self> {
        Ok(Self {
            http_rpc_url: ChainName::Arbitrum.rpc_url()?,
        })
    }
}

impl Chain for ArbitrumNetwork {
    type Network = Ethereum;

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
