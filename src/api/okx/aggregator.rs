use crate::api::okx::swap::SwapManager;
use crate::api::okx::{approval::ApprovalManager, quote::QuoteManager};
use alloy::primitives::{Address, B256, U256};
use eyre::Result;

pub struct Aggregator {
    pub approval_manager: ApprovalManager,
    pub quote_manager: QuoteManager,
    pub swap_manager: SwapManager,
}

impl Aggregator {
    pub fn new() -> Self {
        Self {
            approval_manager: ApprovalManager::new(),
            quote_manager: QuoteManager::new(),
            swap_manager: SwapManager::new(),
        }
    }

    pub async fn approve_token(
        &self,
        rpc_url: &str,
        chain_id: String,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
        Ok(self
            .approval_manager
            .approve_token(rpc_url, chain_id, token_address, amount)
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
