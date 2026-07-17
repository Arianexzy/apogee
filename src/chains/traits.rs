use std::{env, fmt, str::FromStr, time::Duration};

use alloy::{
    network::Network, primitives::Address, providers::Provider, transports::http::reqwest::Url,
};
use clap::ValueEnum;
use eyre::{Context, Result};
use serde::Serialize;

use crate::{
    chains::{
        arbitrum::ArbitrumNetwork, base::BaseNetwork, bnb::BnbNetwork, ethereum::EthereumNetwork,
        polygon::PolygonNetwork,
    },
    config::app::Signer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiptPolicy {
    pub confirmations: u64,
    pub timeout: Duration,
}

#[derive(Debug, Clone, Copy)]
pub struct ChainMetadata {
    pub name: ChainName,
    pub id: u64,
    pub reference_assets: &'static [Address],
    pub settlement_token: Address,
    pub native_token: Address,
    pub nfpm: Address,
    pub coingecko_platform: &'static str,
    pub receipt_policy: ReceiptPolicy,
}

pub trait Chain: Clone + Send + Sync + 'static {
    type Network: Network;

    fn metadata(&self) -> &'static ChainMetadata;
    fn http_rpc_url(&self) -> &Url;
    fn http_provider(self) -> impl Provider<Self::Network>;
    fn write_provider(self, signer: Signer) -> impl Provider<Self::Network>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChainName {
    Arbitrum,
    Base,
    Bnb,
    Ethereum,
    Polygon,
}

impl ChainName {
    #[must_use]
    pub const fn rpc_env(self) -> &'static str {
        match self {
            Self::Arbitrum => "ARBITRUM_HTTP_RPC_URL",
            Self::Base => "BASE_HTTP_RPC_URL",
            Self::Bnb => "BNB_HTTP_RPC_URL",
            Self::Ethereum => "ETHEREUM_HTTP_RPC_URL",
            Self::Polygon => "POLYGON_HTTP_RPC_URL",
        }
    }

    pub fn rpc_url(self) -> Result<Url> {
        let key = self.rpc_env();
        let url = env::var(key)
            .wrap_err_with(|| format!("{key} is not set"))?
            .parse::<Url>()
            .wrap_err_with(|| format!("{key} is not a valid HTTP URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            eyre::bail!("{key} must use HTTP or HTTPS");
        }
        Ok(url)
    }
}

impl fmt::Display for ChainName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Arbitrum => "arbitrum",
            Self::Base => "base",
            Self::Bnb => "bnb",
            Self::Ethereum => "ethereum",
            Self::Polygon => "polygon",
        })
    }
}

impl FromStr for ChainName {
    type Err = eyre::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "arbitrum" => Ok(Self::Arbitrum),
            "base" => Ok(Self::Base),
            "bnb" => Ok(Self::Bnb),
            "ethereum" => Ok(Self::Ethereum),
            "polygon" => Ok(Self::Polygon),
            _ => eyre::bail!("unsupported chain: {value}"),
        }
    }
}

#[derive(Clone)]
pub enum SupportedChain {
    Arbitrum(ArbitrumNetwork),
    Base(BaseNetwork),
    Bnb(BnbNetwork),
    Ethereum(EthereumNetwork),
    Polygon(PolygonNetwork),
}

impl SupportedChain {
    pub fn from_name(name: ChainName) -> Result<Self> {
        match name {
            ChainName::Arbitrum => Ok(Self::Arbitrum(ArbitrumNetwork::from_env()?)),
            ChainName::Base => Ok(Self::Base(BaseNetwork::from_env()?)),
            ChainName::Bnb => Ok(Self::Bnb(BnbNetwork::from_env()?)),
            ChainName::Ethereum => Ok(Self::Ethereum(EthereumNetwork::from_env()?)),
            ChainName::Polygon => Ok(Self::Polygon(PolygonNetwork::from_env()?)),
        }
    }
}

pub async fn validate_provider_chain<C, P>(chain: &C, provider: &P) -> Result<()>
where
    C: Chain,
    P: Provider<C::Network>,
{
    let actual = provider
        .get_chain_id()
        .await
        .wrap_err("failed to query RPC chain ID")?;
    let expected = chain.metadata().id;
    if actual != expected {
        eyre::bail!(
            "RPC chain mismatch: {} expects chain ID {expected}, endpoint returned {actual}",
            chain.metadata().name
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use alloy::{network::Ethereum, providers::ProviderBuilder, transports::mock::Asserter};

    use super::*;

    const TEST_METADATA: ChainMetadata = ChainMetadata {
        name: ChainName::Base,
        id: 8_453,
        reference_assets: &[],
        settlement_token: Address::ZERO,
        native_token: Address::ZERO,
        nfpm: Address::ZERO,
        coingecko_platform: "test",
        receipt_policy: ReceiptPolicy {
            confirmations: 1,
            timeout: Duration::from_secs(1),
        },
    };

    #[derive(Clone)]
    struct TestChain {
        asserter: Asserter,
        url: Url,
    }

    impl Chain for TestChain {
        type Network = Ethereum;

        fn metadata(&self) -> &'static ChainMetadata {
            &TEST_METADATA
        }

        fn http_rpc_url(&self) -> &Url {
            &self.url
        }

        fn http_provider(self) -> impl Provider<Self::Network> {
            ProviderBuilder::new().connect_mocked_client(self.asserter)
        }

        fn write_provider(self, _signer: Signer) -> impl Provider<Self::Network> {
            ProviderBuilder::new().connect_mocked_client(self.asserter)
        }
    }

    #[test]
    fn parses_chain_names_case_insensitively() {
        assert_eq!(
            "BASE".parse::<ChainName>().expect("valid chain"),
            ChainName::Base
        );
        assert_eq!(
            "ETHEREUM".parse::<ChainName>().expect("valid chain"),
            ChainName::Ethereum
        );
        assert!("mainnet".parse::<ChainName>().is_err());
    }

    #[tokio::test]
    async fn validates_rpc_chain_id_with_mock_transport() {
        let asserter = Asserter::new();
        asserter.push_success(&8_453_u64);
        let chain = TestChain {
            asserter,
            url: Url::parse("http://localhost:8545").expect("valid URL"),
        };
        let provider = chain.clone().http_provider();
        validate_provider_chain(&chain, &provider)
            .await
            .expect("matching chain ID");
    }
}
