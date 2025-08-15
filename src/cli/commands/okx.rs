/// THIS IS FOR TESTING ONLY!!! THESE COMMANDS SHOULD BE DELETED IN PRODUCTION
use crate::config::{base_http_rpc_url_as_str, get_apogee_wallet_address};
use crate::dex::base::addresses::WETH_ADDRESS;
use crate::{
    api::okx::aggregator::Aggregator, config::base_chain_id, dex::base::addresses::USDC_ADDRESS,
};
use alloy::primitives::U256;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum OkxCommands {
    ApproveToken,
    GetSwapQuote,
    GetSwapTx,
}

impl OkxCommands {
    pub async fn handle_okx(cmd: OkxCommands) -> Result<()> {
        let okx_service = OkxService::new();

        match cmd {
            OkxCommands::ApproveToken => okx_service.approve_token().await?,
            OkxCommands::GetSwapQuote => okx_service.get_swap_quote().await?,
            OkxCommands::GetSwapTx => okx_service.get_swap_tx().await?,
        };

        Ok(())
    }
}

pub struct OkxService {}

impl OkxService {
    pub fn new() -> Self {
        Self {}
    }

    pub async fn approve_token(&self) -> Result<()> {
        let aggregator = Aggregator::new();
        let base_http_url = base_http_rpc_url_as_str();

        let chain_id = base_chain_id();
        let token_address = USDC_ADDRESS;
        let amount = U256::from(100);

        let rpc_url = base_http_url.as_str();

        let tx_hash = aggregator
            .approve_token(rpc_url, chain_id, token_address, amount)
            .await?
            .unwrap();

        println!("TX Hash: {:?}", tx_hash);

        Ok(())
    }

    pub async fn get_swap_quote(&self) -> Result<()> {
        let aggregator = Aggregator::new();
        let chain_id = base_chain_id();
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(10000000);
        let slippage = "0.005".to_string();

        aggregator
            .get_swap_quote(chain_id, from_token, to_token, amount, slippage)
            .await?;

        Ok(())
    }

    pub async fn get_swap_tx(&self) -> Result<()> {
        let aggregator = Aggregator::new();
        let chain_id = base_chain_id();
        let from_token = USDC_ADDRESS;
        let to_token = WETH_ADDRESS;
        let amount = U256::from(10000000);
        let wallet_address = get_apogee_wallet_address();
        let slippage = "0.005".to_string();

        aggregator
            .get_swap_transaction(
                chain_id,
                from_token,
                to_token,
                amount,
                wallet_address,
                slippage,
            )
            .await?;

        Ok(())
    }
}
