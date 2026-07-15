use alloy::primitives::Address;
use eyre::Result;
use serde::Deserialize;

use super::client::{QueryStringBuilder, build_query_from_pairs};

pub struct ApproveParams {
    pub chain_index: String,
    pub token_contract_address: Address,
    pub approve_amount: String,
}

impl QueryStringBuilder for ApproveParams {
    fn build_query_string(&self) -> Result<String> {
        let token = self.token_contract_address.to_string();
        Ok(build_query_from_pairs(&[
            ("chainIndex", &self.chain_index),
            ("tokenContractAddress", &token),
            ("approveAmount", &self.approve_amount),
        ]))
    }
}

#[derive(Debug, Deserialize)]
pub struct ApproveTransactionData {
    #[serde(rename = "dexContractAddress")]
    pub dex_contract_address: String,
}
