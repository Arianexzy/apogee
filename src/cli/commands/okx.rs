/// THIS IS FOR TESTING ONLY!!! THESE COMMANDS SHOULD BE DELETED IN PRODUCTION
use crate::{
    api::okx::aggregator::Aggregator,
    config::chains::base::BaseNetwork,
    dex::base::addresses::{ETH_ADDRESS, USDC_ADDRESS, WETH_ADDRESS},
};
use alloy::primitives::U256;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum OkxCommands {
    ExecuteSwap,
}

impl OkxCommands {
    pub async fn handle_okx(cmd: OkxCommands) -> Result<()> {
        let okx_service = OkxService::new();

        match cmd {
            OkxCommands::ExecuteSwap => okx_service.execute_swap().await?,
        };

        Ok(())
    }
}

pub struct OkxService {
    aggregator: Aggregator,
}

impl OkxService {
    pub fn new() -> Self {
        let base_network = BaseNetwork::from_env();
        Self {
            aggregator: Aggregator::new(
                base_network.http_rpc_url.to_string(),
                base_network.chain_id,
            )
            .unwrap(),
        }
    }

    pub async fn execute_swap(&self) -> Result<()> {
        let native_token_address = ETH_ADDRESS;
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(10000);
        let slippage = "0.005".to_string();

        self.aggregator
            .execute_swap(native_token_address, from_token, to_token, amount, slippage)
            .await?;
        Ok(())
    }
}
