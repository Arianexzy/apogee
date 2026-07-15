use std::time::Duration;

use alloy::{
    network::{AnyNetwork, EthereumWallet},
    providers::{Provider, ProviderBuilder},
};

use crate::{
    chains::{
        Chain, ChainMetadata, ChainName, ReceiptPolicy,
        addresses::{
            BNB_NONFUNGIBLE_POSITION_MANAGER, BNB_USDC_ADDRESS, BNB_USDT_ADDRESS, BNB_WETH_ADDRESS,
            OKX_NATIVE_TOKEN_ADDRESS,
        },
    },
    config::app::Signer,
};

const METADATA: ChainMetadata = ChainMetadata {
    name: ChainName::Bnb,
    id: 56,
    reference_assets: &[
        BNB_USDC_ADDRESS,
        BNB_USDT_ADDRESS,
        BNB_WETH_ADDRESS,
        OKX_NATIVE_TOKEN_ADDRESS,
    ],
    settlement_token: BNB_USDT_ADDRESS,
    native_token: OKX_NATIVE_TOKEN_ADDRESS,
    nfpm: BNB_NONFUNGIBLE_POSITION_MANAGER,
    coingecko_platform: "binance-smart-chain",
    receipt_policy: ReceiptPolicy {
        confirmations: 1,
        timeout: Duration::from_secs(60),
    },
};

#[derive(Debug, Clone)]
pub struct BnbNetwork {
    http_rpc_url: reqwest::Url,
}

impl BnbNetwork {
    pub fn from_env() -> eyre::Result<Self> {
        Ok(Self {
            http_rpc_url: ChainName::Bnb.rpc_url()?,
        })
    }
}

impl Chain for BnbNetwork {
    type Network = AnyNetwork;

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
