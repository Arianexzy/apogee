use crate::chains::{
    Chain,
    addresses::{
        POLYGON_ETH_ADDRESS, POLYGON_NONFUNGIBLE_POSITION_MANAGER, POLYGON_USDC_ADDRESS,
        POLYGON_WETH_ADDRESS, POLYGON_WPOL_ADDRESS,
    },
};
use crate::config::APP_CONFIG;
use alloy::{
    primitives::{Address, Log},
    providers::{PendingTransactionBuilder, Provider, ProviderBuilder, WsConnect},
    sol_types::SolEvent,
    transports::http::reqwest::Url,
};
use alloy_network::{AnyNetwork, AnyTransactionReceipt, EthereumWallet, ReceiptResponse};
use eyre::{Result, eyre};
use serde::Deserialize;
use std::any::type_name;
use std::env;

#[derive(Debug, Clone)]
pub struct PolygonNetwork {
    pub chain_id: u64,
    pub http_rpc_url: Url,
    pub wss_rpc_url: Url,
}

impl PolygonNetwork {
    pub fn from_env() -> Self {
        let chain_id: u64 = env::var("POLYGON_CHAIN_ID")
            .expect("POLYGON_CHAIN_ID is not set")
            .parse()
            .expect("Invalid POLYGON_CHAIN_ID");

        let http_rpc_url = env::var("POLYGON_HTTP_RPC_URL")
            .expect("POLYGON_HTTP_RPC_URL is not set")
            .parse()
            .expect("Invalid POLYGON_HTTP_RPC_URL");

        let wss_rpc_url = env::var("POLYGON_WSS_RPC_URL")
            .expect("POLYGON_WSS_RPC_URL is not set")
            .parse()
            .expect("Invalid POLYGON_WCC_RPC_URL");

        Self {
            chain_id,
            http_rpc_url,
            wss_rpc_url,
        }
    }
}

impl Chain for PolygonNetwork {
    type Network = AnyNetwork;
    type Receipt = AnyTransactionReceipt;

    fn id(&self) -> u64 {
        self.chain_id
    }

    fn http_rpc_url(&self) -> Url {
        self.http_rpc_url.clone()
    }

    fn wss_rpc_url(&self) -> Option<Url> {
        Some(self.wss_rpc_url.clone())
    }

    async fn http_provider(&self) -> Result<impl Provider<Self::Network>> {
        Ok(ProviderBuilder::new_with_network::<Self::Network>().connect_http(self.http_rpc_url()))
    }

    async fn write_provider(self) -> Result<impl Provider<Self::Network>> {
        let signer = &APP_CONFIG.signer;
        let wallet = EthereumWallet::from(signer);

        let provider = ProviderBuilder::new_with_network::<Self::Network>()
            .wallet(wallet)
            .connect_http(self.http_rpc_url);
        Ok(provider)
    }

    async fn ws_provider(&self) -> Result<Option<impl Provider<Self::Network>>> {
        let ws = WsConnect::new(self.wss_rpc_url().unwrap());
        Ok(Some(
            ProviderBuilder::new_with_network::<Self::Network>()
                .connect_ws(ws)
                .await?,
        ))
    }

    fn stable_coins(&self) -> &'static [Address] {
        &[
            POLYGON_USDC_ADDRESS,
            POLYGON_WETH_ADDRESS,
            POLYGON_ETH_ADDRESS,
            POLYGON_WPOL_ADDRESS,
        ]
    }

    fn usdc_address(&self) -> Address {
        POLYGON_USDC_ADDRESS
    }

    fn weth_address(&self) -> Address {
        POLYGON_WETH_ADDRESS
    }

    fn eth_address(&self) -> Address {
        POLYGON_ETH_ADDRESS
    }

    fn nfpm_address(&self) -> Address {
        POLYGON_NONFUNGIBLE_POSITION_MANAGER
    }

    fn coingecko_platform(&self) -> &'static str {
        "polygon-pos"
    }

    async fn process_transaction<T>(
        &self,
        pending_tx: PendingTransactionBuilder<Self::Network>,
    ) -> Result<(String, u64, bool, Log<T>)>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        let receipt = pending_tx
            .with_required_confirmations(2)
            .get_receipt()
            .await?;

        let success = receipt.status();
        let tx_hash = receipt.transaction_hash();
        let gas_used = receipt.gas_used();

        println!("Tx Hash: {:?} (Success: {})", tx_hash, success);

        if !success {
            return Err(eyre!("Transaction reverted with gas used: {}", gas_used));
        }

        // Decode log directly from AnyNetwork receipt
        let maybe_log = receipt.decoded_log::<T>();
        let event_name = type_name::<T>().split("::").last().unwrap_or("Unknown");
        let log = maybe_log.ok_or_else(|| eyre!("{} log event not emitted", event_name))?;

        Ok((format!("{:?}", tx_hash), gas_used, success, log))
    }
}
