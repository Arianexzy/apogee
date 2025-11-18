use crate::chains::base::BaseNetwork;
use alloy::{
    network::Network,
    primitives::{Address, Log},
    providers::PendingTransactionBuilder,
    providers::Provider,
    sol_types::SolEvent,
    transports::http::reqwest::Url,
};
use eyre::Result;
use serde::Deserialize;
use std::sync::Arc;

/// Trait for chain-specific configurations and providers
pub trait Chain: Clone + Send + Sync + 'static {
    /// The Alloy network type for this chain (e.g. Optimism, Ethereum)
    type Network: Network;

    /// The network's receipt response type (e.g., OpTransactionReceipt for Optimism, TransactionReceipt for Ethereum).
    type Receipt: 'static;

    /// Chain ID
    fn id(&self) -> u64;

    /// HTTP RPC URL
    fn http_rpc_url(&self) -> Url;

    /// Optional WSS RPC URL
    fn wss_rpc_url(&self) -> Option<Url>;

    /// Chain-specific stable coins
    fn stable_coins(&self) -> &'static [Address];

    /// Chain-specific USDC address
    fn usdc_address(&self) -> Address;

    /// Chain-specific WETH address
    fn weth_address(&self) -> Address;

    /// Chain-specific WETH address
    fn eth_address(&self) -> Address;

    /// Non-Fungible Position Manager address
    fn nfpm_address(&self) -> Address;

    /// Chain-specific API call to CoinGecko
    fn coingecko_platform(&self) -> &'static str;

    /// Create an HTTP provider (read-only)
    async fn http_provider(&self) -> Result<impl Provider<Self::Network>>;

    /// Create a write provider with signer
    async fn write_provider(&self) -> Result<impl Provider<Self::Network>>;

    /// Create a WS provider if available
    async fn ws_provider(&self) -> Result<Option<impl Provider<Self::Network>>>;

    /// Process a transaction for this chain: wait for confirmation, get the receipt, extract status/hash/gas, and decode the event log.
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
    Base(BaseNetwork),
    // Arbitrum(ArbitrumNetwork),
}

impl SupportedChain {
    /// Parse from string (for CLI)
    pub fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "base" => Ok(Self::Base(BaseNetwork::from_env())),
            // "arbitrum" => Ok(Self::Arbitrum(ArbitrumNetwork::from_env())),
            _ => eyre::bail!("Unsupported chain: {}", s),
        }
    }
}
