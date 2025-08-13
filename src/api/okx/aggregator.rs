use crate::api::okx::approval::ApprovalManager;
use crate::api::okx::swap::SwapManager;
use crate::config::okx_base_url;
use alloy::primitives::{Address, B256, U256};
use eyre::Result;

pub struct Aggregator {
    pub base_url: String,
    pub approval_manager: ApprovalManager,
    pub swap_manager: SwapManager,
}

impl Aggregator {
    pub fn new() -> Self {
        Self {
            base_url: okx_base_url(),
            approval_manager: ApprovalManager::new(),
            swap_manager: SwapManager::default(),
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

    pub fn swap(&self) -> &SwapManager {
        &self.swap_manager
    }
}
