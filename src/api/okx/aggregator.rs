use crate::api::okx::approval::ApprovalManager;
use crate::api::okx::swap::SwapManager;
use crate::config::okx_base_url;
use crate::utils::signer;
use alloy::primitives::{Address, U256};
use eyre::Result;

struct Aggregator {
    base_url: String,
    approval_manager: ApprovalManager,
    swap_manager: SwapManager,
}

impl Aggregator {
    pub fn new() -> Self {
        Self {
            base_url: okx_base_url(),
            approval_manager: ApprovalManager::new(),
            swap_manager: SwapManager::default(),
        }
    }

    pub fn approval(&self) -> &ApprovalManager {
        &self.approval_manager
    }

    pub fn swap(&self) -> &SwapManager {
        &self.swap_manager
    }
}
