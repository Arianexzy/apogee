/// THIS IS FOR TESTING ONLY!!! THESE COMMANDS SHOULD BE DELETED IN PRODUCTION
use crate::{
    api::okx::aggregator::Aggregator,
    config::{base_chain_id, base_http_rpc_url_as_str, get_apogee_wallet_address},
    dex::base::addresses::{ETH_ADDRESS, USDC_ADDRESS, WETH_ADDRESS},
};
use alloy::primitives::U256;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum OkxCommands {
    ApproveToken,
    ExecuteSwap,
    GetSwapQuote,
    GetSwapTx,
}

impl OkxCommands {
    pub async fn handle_okx(cmd: OkxCommands) -> Result<()> {
        let okx_service = OkxService::new();

        match cmd {
            OkxCommands::ApproveToken => okx_service.approve_token().await?,
            OkxCommands::ExecuteSwap => okx_service.execute_swap().await?,
            OkxCommands::GetSwapQuote => okx_service.get_swap_quote().await?,
            OkxCommands::GetSwapTx => okx_service.get_swap_tx().await?,
        };

        Ok(())
    }
}

pub struct OkxService {
    aggregator: Aggregator,
}

impl OkxService {
    pub fn new() -> Self {
        Self {
            aggregator: Aggregator::new(base_http_rpc_url_as_str(), base_chain_id()).unwrap(),
        }
    }

    pub async fn execute_swap(&self) -> Result<()> {
        let native_token_address = ETH_ADDRESS;
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(1000000);
        let slippage = "0.005".to_string();

        self.aggregator
            .execute_swap(native_token_address, from_token, to_token, amount, slippage)
            .await?;
        Ok(())
    }

    pub async fn approve_token(&self) -> Result<()> {
        let token_address = USDC_ADDRESS;
        let amount = U256::from(1000);

        let tx_hash = self
            .aggregator
            .approve_token(token_address, amount)
            .await?
            .unwrap();

        println!("TX Hash: {:?}", tx_hash);

        Ok(())
    }

    pub async fn get_swap_quote(&self) -> Result<()> {
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(10000000);
        let slippage = "0.005".to_string();

        self.aggregator
            .get_swap_quote(from_token, to_token, amount, slippage)
            .await?;

        Ok(())
    }

    pub async fn get_swap_tx(&self) -> Result<()> {
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(10000000);
        let wallet_address = get_apogee_wallet_address();
        let slippage = "0.005".to_string();

        self.aggregator
            .get_swap_transaction(from_token, to_token, amount, wallet_address, slippage)
            .await?;

        Ok(())
    }
}
