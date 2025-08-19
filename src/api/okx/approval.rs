use super::{
    client::{OkxClient, QueryStringBuilder, build_query_from_pairs},
    utils::web3::Web3,
};
use alloy::primitives::{Address, B256, Bytes, U256};
use alloy::providers::Provider;
use eyre::{eyre, Result};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;

#[derive(Serialize)]
struct ApproveParams {
    #[serde(rename = "chainIndex")]
    chain_index: String,
    #[serde(rename = "tokenContractAddress")]
    token_contract_address: String,
    #[serde(rename = "approveAmount")]
    approve_amount: String,
}

impl QueryStringBuilder for ApproveParams {
    fn build_query_string(&self) -> Result<String> {
        Ok(build_query_from_pairs(&[
            ("chainIndex", &self.chain_index),
            ("tokenContractAddress", &self.token_contract_address),
            ("approveAmount", &self.approve_amount),
        ]))
    }
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct ApproveTransactionData {
    pub data: String,
    #[serde(rename = "dexContractAddress")]
    pub dex_contract_address: String,
    #[serde(rename = "gasLimit")]
    pub gas_limit: String,
    #[serde(rename = "gasPrice")]
    pub gas_price: String,
}

pub struct ApprovalManager {
    client: OkxClient,
    web3: Arc<Web3>,
}

impl ApprovalManager {
    pub fn new(web3: Arc<Web3>) -> Self {
        Self {
            client: OkxClient::new(),
            web3,
        }
    }

    pub async fn approve_token(
        &self,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
      
        // TODO: This looks a bit bloated of a function.  Would like to refactor it down
      
        let approve_data = self
            .get_approve_transaction(token_address, &amount.to_string())
            .await?;

        let spender: Address = approve_data.dex_contract_address.parse()?;
        let calldata: Bytes = approve_data.data.parse()?;
        
        let wallet = self.web3.app.wallet_address;
        let signer = &self.web3.app.signer;

        // Check current allowance
        let current_allowance = self
            .web3
            .check_allowance(token_address, wallet, spender)
            .await?;
        if current_allowance >= amount {
            println!("Sufficent allowance already exists");
            return Ok(None);
        }
        println!("Insufficient allowance, approving tokens...");

        let (gas_limit, nonce, gas_price) = self
            .web3
            .get_web3_params(wallet, token_address, calldata.clone())
            .await?;

        let signed_provider = self.web3.create_signed_provider(signer)?;

        let tx = self
            .web3
            .build_tx_request(token_address, calldata, gas_limit, nonce, gas_price);

        // Send tx and wait for receipt
        let pending_tx = signed_provider.send_transaction(tx).await?;
        let receipt = pending_tx.get_receipt().await?;
        
        let interval_in_secs = 2;
        let max_attempts = 10;
        self.poll_allowance_until_updated(
            token_address,
            wallet,
            spender,
            amount,
            Duration::from_secs(interval_in_secs),
            max_attempts,
        )
        .await?;

        Ok(Some(receipt.transaction_hash))
    }

    async fn get_approve_transaction(
        &self,
        token_address: Address,
        amount: &str,
    ) -> Result<ApproveTransactionData> {
        let chain_id = self.web3.chain_id();
        let params = ApproveParams {
            chain_index: chain_id.clone(),
            token_contract_address: format!("{:?}", token_address),
            approve_amount: amount.to_string(),
        };

        self.client.get("approve-transaction", &params).await
    }

    async fn poll_allowance_until_updated(
        &self,
        token_address: Address,
        wallet_address: Address,
        spender_address: Address,
        required_amount: U256,
        poll_interval: Duration,
        max_attempts: usize,
    ) -> Result<()> {
        for attempt in 1..=max_attempts {
            let current_allowance = self
                .web3
                .check_allowance(token_address, wallet_address, spender_address)
                .await?;

            if current_allowance >= required_amount {
                println!("Allowance updated successfully after {} attempts.", attempt);
                return Ok(());
            }
            println!(
                "Allowance not yet updated (current: {}, required: {}). Retrying... (Attempt {}/{})",
                current_allowance, required_amount, attempt, max_attempts
            );
            sleep(poll_interval).await;
        }

        Err(eyre!(
            "Polling timed out after {} attempts: Allowance not updated",
            max_attempts
        ))
    }
}
