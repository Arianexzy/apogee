use std::time::Duration;

use alloy::{
    network::{AnyNetwork, EthereumWallet},
    providers::{Provider, ProviderBuilder},
};

use crate::{
    chains::{
        Chain, ChainMetadata, ChainName, ReceiptPolicy,
        addresses::{
            OKX_NATIVE_TOKEN_ADDRESS, POLYGON_NONFUNGIBLE_POSITION_MANAGER, POLYGON_USDC_ADDRESS,
            POLYGON_WETH_ADDRESS, POLYGON_WPOL_ADDRESS,
        },
    },
    config::app::Signer,
};

const METADATA: ChainMetadata = ChainMetadata {
    name: ChainName::Polygon,
    id: 137,
    reference_assets: &[
        POLYGON_USDC_ADDRESS,
        POLYGON_WETH_ADDRESS,
        OKX_NATIVE_TOKEN_ADDRESS,
        POLYGON_WPOL_ADDRESS,
    ],
    settlement_token: POLYGON_USDC_ADDRESS,
    native_token: OKX_NATIVE_TOKEN_ADDRESS,
    nfpm: POLYGON_NONFUNGIBLE_POSITION_MANAGER,
    coingecko_platform: "polygon-pos",
    receipt_policy: ReceiptPolicy {
        confirmations: 2,
        timeout: Duration::from_secs(120),
    },
};

#[derive(Debug, Clone)]
pub struct PolygonNetwork {
    http_rpc_url: reqwest::Url,
}

impl PolygonNetwork {
    pub fn from_env() -> eyre::Result<Self> {
        Ok(Self {
            http_rpc_url: ChainName::Polygon.rpc_url()?,
        })
    }
}

impl Chain for PolygonNetwork {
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
