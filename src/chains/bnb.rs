use crate::chains::{
    Chain,
    addresses::{
        BNB_ETH_ADDRESS, BNB_NONFUNGIBLE_POSITION_MANAGER, BNB_USDC_ADDRESS, BNB_USDT_ADDRESS,
        BNB_WETH_ADDRESS,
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
use tokio::time::{Duration, timeout};

#[derive(Debug, Clone)]
pub struct BnbNetwork {
    pub chain_id: u64,
    pub http_rpc_url: Url,
    pub wss_rpc_url: Url,
}

impl BnbNetwork {
    pub fn from_env() -> Self {
        let chain_id: u64 = env::var("BNB_CHAIN_ID")
            .expect("BNB_CHAIN_ID is not set")
            .parse()
            .expect("Invalid BNB_CHAIN_ID");

        let http_rpc_url = env::var("BNB_HTTP_RPC_URL")
            .expect("BNB_HTTP_RPC_URL is not set")
            .parse()
            .expect("Invalid BNB_HTTP_RPC_URL");

        let wss_rpc_url = env::var("BNB_WSS_RPC_URL")
            .expect("BNB_WSS_RPC_URL is not set")
            .parse()
            .expect("Invalid BNB_WCC_RPC_URL");

        Self {
            chain_id,
            http_rpc_url,
            wss_rpc_url,
        }
    }
}

impl Chain for BnbNetwork {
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
            BNB_USDC_ADDRESS,
            BNB_USDT_ADDRESS,
            BNB_WETH_ADDRESS,
            BNB_ETH_ADDRESS,
        ]
    }

    fn usdc_address(&self) -> Address {
        BNB_USDC_ADDRESS
    }

    fn weth_address(&self) -> Address {
        BNB_WETH_ADDRESS
    }

    fn eth_address(&self) -> Address {
        BNB_ETH_ADDRESS
    }

    fn nfpm_address(&self) -> Address {
        BNB_NONFUNGIBLE_POSITION_MANAGER
    }

    fn coingecko_platform(&self) -> &'static str {
        "binance-smart-chain"
    }

    /// For other chains, I was using 2 confirmations but for BNB, that seems to be too much and when Alloy polls the RPC, its not getting the second confirmation so the Mint NFT function just hangs forever while Alloy is waiting. So for BNB, I am removing the confirmations and adding a timeout so it will stop hanging
    async fn process_transaction<T>(
        &self,
        pending_tx: PendingTransactionBuilder<Self::Network>,
    ) -> Result<(String, u64, bool, Log<T>)>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        // Log the hash immediately
        let tx_hash = *pending_tx.tx_hash();
        println!(
            "  ⏳ Transaction broadcasted: {:?}. Waiting for receipt...",
            tx_hash
        );

        // Define a timeout duration (e.g., 60 seconds)
        let wait_duration = Duration::from_secs(60);

        // Fetch receipt with a Timeout
        let receipt_result = timeout(wait_duration, pending_tx.get_receipt()).await;

        // Handle the timeout logic
        let receipt = match receipt_result {
            Ok(inner_result) => inner_result?,
            Err(_) => {
                // The timeout elapsed
                return Err(eyre!(
                    "Timeout waiting for receipt for tx: {:?}. Check BscScan.",
                    tx_hash
                ));
            }
        };

        let success = receipt.status();
        let gas_used = receipt.gas_used();

        println!("  ✅ Receipt found! (Success: {})", success);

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
