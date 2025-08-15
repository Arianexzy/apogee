use crate::api::okx::swap::SwapManager;
use crate::api::okx::utils::web3::Web3Utils;
use crate::api::okx::{approval::ApprovalManager, quote::QuoteManager};
use alloy::primitives::{Address, B256, U256};
use eyre::Result;
use std::sync::Arc;

pub struct Aggregator {
    pub approval_manager: ApprovalManager,
    pub quote_manager: QuoteManager,
    pub swap_manager: SwapManager,
}

impl Aggregator {
    pub fn new(rpc_url: String) -> Result<Self> {
        let web3 = Arc::new(Web3Utils::new(rpc_url)?);

        Ok(Self {
            approval_manager: ApprovalManager::new(web3.clone()),
            quote_manager: QuoteManager::new(),
            swap_manager: SwapManager::new(web3.clone()),
        })
    }

    pub async fn approve_token(
        &self,
        chain_id: String,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
        Ok(self
            .approval_manager
            .approve_token(chain_id, token_address, amount)
            .await?)
    }

    pub async fn get_swap_quote(
        &self,
        chain_id: String,
        from_token: Address,
        to_token: Address,
        amount: U256,
        slippage: String,
    ) -> Result<()> {
        let quote_data = self
            .quote_manager
            .get_swap_quote(chain_id, from_token, to_token, amount, slippage)
            .await?;

        println!("Quote Data: {:?}", quote_data);

        Ok(())
    }

    pub async fn get_swap_transaction(
        &self,
        chain_id: String,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet_address: Address,
        slippage: String,
    ) -> Result<()> {
        let swap_data = self
            .swap_manager
            .get_swap_transaction(
                chain_id,
                from_token,
                to_token,
                amount,
                wallet_address,
                slippage,
            )
            .await?;

        println!("Swap Data: {:?}", swap_data);

        Ok(())
    }
}
