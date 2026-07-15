use alloy::primitives::{Address, U256};
use eyre::Result;
use serde::Deserialize;

use super::client::{QueryStringBuilder, build_query_from_pairs};

pub struct SwapParams {
    pub chain_index: String,
    pub from_token: Address,
    pub to_token: Address,
    pub amount: U256,
    pub wallet_address: Address,
    pub slippage_percent: String,
}

impl QueryStringBuilder for SwapParams {
    fn build_query_string(&self) -> Result<String> {
        let from_token = self.from_token.to_string();
        let to_token = self.to_token.to_string();
        let amount = self.amount.to_string();
        let wallet = self.wallet_address.to_string();
        Ok(build_query_from_pairs(&[
            ("chainIndex", &self.chain_index),
            ("fromTokenAddress", &from_token),
            ("toTokenAddress", &to_token),
            ("amount", &amount),
            ("userWalletAddress", &wallet),
            ("slippagePercent", &self.slippage_percent),
        ]))
    }
}

#[derive(Debug, Deserialize)]
pub struct SwapData {
    #[serde(rename = "routerResult")]
    pub router_result: Option<RouterResult>,
    pub tx: SwapTransactionData,
}

#[derive(Debug, Deserialize)]
pub struct RouterResult {
    #[serde(rename = "chainIndex")]
    pub chain_index: Option<String>,
    #[serde(rename = "toTokenAmount")]
    pub to_token_amount: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SwapTransactionData {
    pub data: String,
    pub from: Option<String>,
    pub to: String,
    pub value: Option<String>,
    #[serde(rename = "minReceiveAmount")]
    pub min_receive_amount: Option<String>,
}
