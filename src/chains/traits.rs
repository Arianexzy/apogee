use crate::chains::{
    arbitrum::ArbitrumNetwork, base::BaseNetwork, bnb::BnbNetwork, polygon::PolygonNetwork,
};
use alloy::{
    network::Network,
    primitives::{Address, Log},
    providers::{PendingTransactionBuilder, Provider},
    sol_types::SolEvent,
    transports::http::reqwest::Url,
};
use eyre::Result;
use serde::Deserialize;

/// Trait for chain-specific configurations
pub trait Chain: Clone + 'static {
    /// The Alloy network type for this chain (e.g. Optimism, Ethereum)
    type Network: Network;

    /// The network's receipt response type (e.g., OpTransactionReceipt for Optimism, TransactionReceipt for Ethereum).
    type Receipt: 'static;

    /// Chain ID
    fn id(&self) -> u64;

    /// Chain-specific stable coins
    fn stable_coins(&self) -> &'static [Address];

    /// HTTP RPC URL
    fn http_rpc_url(&self) -> Url;

    /// Optional WSS RPC URL
    fn wss_rpc_url(&self) -> Option<Url>;

    /// Create an HTTP provider (read-only)
    async fn http_provider(&self) -> Result<impl Provider<Self::Network>>;

    /// Create a write provider with signer
    async fn write_provider(self) -> Result<impl Provider<Self::Network>>;

    /// Create a WS provider if available
    async fn ws_provider(&self) -> Result<Option<impl Provider<Self::Network>>>;

    /// Chain-specific USDC address
    fn usdc_address(&self) -> Address;

    /// Chain-specific WETH address
    fn weth_address(&self) -> Address;

    /// Chain-specific ETH address
    fn eth_address(&self) -> Address;

    /// Non-Fungible Position Manager address
    fn nfpm_address(&self) -> Address;

    /// Chain-specific API call to CoinGecko
    fn coingecko_platform(&self) -> &'static str;

    /// Process a transaction for this chain
    async fn process_transaction<T>(
        &self,
        pending_tx: PendingTransactionBuilder<Self::Network>,
    ) -> Result<(String, u64, bool, Log<T>)>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static;
}

/// Enum for supported chains
#[derive(Clone)]
pub enum SupportedChain {
    Arbitrum(ArbitrumNetwork),
    Base(BaseNetwork),
    Polygon(PolygonNetwork),
    Bnb(BnbNetwork),
}

impl SupportedChain {
    /// Parse from string (for CLI)
    pub fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "base" => Ok(Self::Base(BaseNetwork::from_env())),
            "arbitrum" => Ok(Self::Arbitrum(ArbitrumNetwork::from_env())),
            "polygon" => Ok(Self::Polygon(PolygonNetwork::from_env())),
            "bnb" => Ok(Self::Bnb(BnbNetwork::from_env())),
            _ => eyre::bail!("Unsupported chain: {}", s),
        }
    }
}
