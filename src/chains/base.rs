use crate::chains::{
    Chain,
    addresses::{
        BASE_ETH_ADDRESS, BASE_NONFUNGIBLE_POSITION_MANAGER, BASE_USDC_ADDRESS, BASE_WETH_ADDRESS,
    },
};
use crate::config::APP_CONFIG;
use alloy::{
    primitives::{Address, Log},
    providers::{PendingTransactionBuilder, Provider, ProviderBuilder, WsConnect},
    sol_types::SolEvent,
    transports::http::reqwest::Url,
};
use eyre::{Result, eyre};
use op_alloy_network::{EthereumWallet, Optimism, ReceiptResponse};
use op_alloy_rpc_types::OpTransactionReceipt;
use serde::Deserialize;
use std::{any::type_name, env};
use tokio::time::{Duration, timeout};

#[derive(Debug, Clone)]
pub struct BaseNetwork {
    pub chain_id: u64,
    pub http_rpc_url: Url,
    pub wss_rpc_url: Url,
}

impl BaseNetwork {
    pub fn from_env() -> Self {
        let chain_id: u64 = env::var("BASE_CHAIN_ID")
            .expect("BASE_CHAIN_ID is not set")
            .parse()
            .expect("Invalid BASE_CHAIN_ID");

        let http_rpc_url = env::var("BASE_HTTP_RPC_URL")
            .expect("BASE_HTTP_RPC_URL is not set")
            .parse()
            .expect("Invalid BASE_HTTP_RPC_URL");

        let wss_rpc_url = env::var("BASE_WSS_RPC_URL")
            .expect("BASE_WSS_RPC_URL is not set")
            .parse()
            .expect("Invalid BASE_WCC_RPC_URL");

        Self {
            chain_id,
            http_rpc_url,
            wss_rpc_url,
        }
    }
}

impl Chain for BaseNetwork {
    type Network = Optimism;
    type Receipt = OpTransactionReceipt;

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
        &[BASE_USDC_ADDRESS, BASE_WETH_ADDRESS, BASE_ETH_ADDRESS]
    }

    fn usdc_address(&self) -> Address {
        BASE_USDC_ADDRESS
    }

    fn weth_address(&self) -> Address {
        BASE_WETH_ADDRESS
    }

    fn eth_address(&self) -> Address {
        BASE_ETH_ADDRESS
    }

    fn nfpm_address(&self) -> Address {
        BASE_NONFUNGIBLE_POSITION_MANAGER
    }

    fn coingecko_platform(&self) -> &'static str {
        "base"
    }

    async fn process_transaction<T>(
        &self,
        pending_tx: PendingTransactionBuilder<Self::Network>,
    ) -> Result<(String, u64, bool, Log<T>)>
    where
        T: SolEvent + for<'de> Deserialize<'de> + 'static,
    {
        // 1. Log immediately
        let tx_hash = *pending_tx.tx_hash();
        println!(
            "  ⏳ Transaction broadcasted: {:?}. Waiting for receipt...",
            tx_hash
        );

        // 2. Define Timeout
        let wait_duration = Duration::from_secs(60);

        // 3. Remove confirmations requirement and wrap in timeout
        let receipt_result = timeout(wait_duration, pending_tx.get_receipt()).await;

        let receipt = match receipt_result {
            Ok(inner_result) => inner_result?,
            Err(_) => {
                return Err(eyre!(
                    "❌ Timeout waiting for receipt for tx: {:?}. Check BaseScan.",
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

        // Decode log directly from Optimism receipt (Notice the .inner usage for OP)
        let maybe_log = receipt.inner.decoded_log::<T>();
        let event_name = type_name::<T>().split("::").last().unwrap_or("Unknown");
        let log = maybe_log.ok_or_else(|| eyre!("{} log event not emitted", event_name))?;

        Ok((format!("{:?}", tx_hash), gas_used, success, log))
    }
}
