use super::utils::{helpers, web3::Web3Utils};
use crate::api::okx::config::OkxConfig;
use alloy::primitives::{Address, B256, Bytes, U256};
use alloy::providers::{Provider, ProviderBuilder};
use alloy::rpc::types::TransactionRequest;
use eyre::Result;
use reqwest;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::sleep;

#[derive(Serialize)]
struct ApproveParams {
    #[serde(rename = "chainIndex")]
    chain_index: String,
    #[serde(rename = "chainId")]
    chain_id: String,
    #[serde(rename = "tokenContractAddress")]
    token_contract_address: String,
    #[serde(rename = "approveAmount")]
    approve_amount: String,
}

#[derive(Deserialize)]
struct ApproveResponse<T> {
    code: String,
    msg: String,
    data: Vec<T>,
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
    config: OkxConfig,
    client: reqwest::Client,
    web3: Arc<Web3Utils>,
}

impl ApprovalManager {
    pub fn new(web3: Arc<Web3Utils>) -> Self {
        Self {
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
            web3,
        }
    }

    pub async fn approve_token(
        &self,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
        // Get approve tx data
        let approve_data = self
            .get_approve_transaction(token_address, &amount.to_string())
            .await?;

        let spender: Address = approve_data.dex_contract_address.parse()?;
        let calldata: Bytes = approve_data.data.parse()?;

        // Create signer and derive wallet address
        let signer = self.web3.get_signer();
        let wallet_address = signer.wallet_address;

        // Check current allowance
        let current_allowance = self
            .web3
            .check_allowance(token_address, wallet_address, spender)
            .await?;
        if current_allowance >= amount {
            println!("Sufficent allowance already exists");
            return Ok(None);
        }
        println!("Insufficient allowance, approving tokens...");

        // Get Web3 data
        let gas_limit = self
            .web3
            .estimate_gas(wallet_address, token_address, calldata.clone())
            .await?;
        let gas_price = self.web3.gas_price().await?;
        let nonce = self.web3.get_nonce(wallet_address).await?;

        // Create signed provider for sending
        let signed_provider = ProviderBuilder::new()
            .wallet(signer.signing_key)
            .connect_http(self.web3.rpc_url().parse()?);

        // Build tx request
        let tx = TransactionRequest::default()
            .to(token_address)
            .input(calldata.into())
            .value(U256::ZERO)
            .gas_limit(gas_limit)
            .gas_price(gas_price)
            .nonce(nonce);

        // Send tx and wait for receipt
        let pending_tx = signed_provider.send_transaction(tx).await?;
        let receipt = pending_tx.get_receipt().await?;

        self.poll_allowance_until_updated(
            token_address,
            wallet_address,
            spender,
            amount,
            Duration::from_secs(2),
            10,
        )
        .await?;

        Ok(Some(receipt.transaction_hash))
    }

    async fn get_approve_transaction(
        &self,
        token_address: Address,
        amount: &str,
    ) -> Result<ApproveTransactionData> {
        let path = "dex/aggregator/approve-transaction";
        let request_path = format!("/api/v5/{}", path);
        let url = format!("{}{}", self.config.okx_base_url(), path);
        let chain_id = self.web3.chain_id();

        let params = ApproveParams {
            chain_index: chain_id.clone(),
            chain_id,
            token_contract_address: format!("{:?}", token_address),
            approve_amount: amount.to_string(),
        };

        let query_string = self.build_query_string(&params)?;

        let headers = self
            .config
            .get_headers("GET", &request_path, Some(&query_string))?;

        let response = self
            .client
            .get(&url)
            .query(&params)
            .headers(helpers::headers_to_reqwest(headers)?)
            .send()
            .await?;

        let status = response.status();
        let response_text = response.text().await?;
        if status != 200 {
            return Err(eyre::eyre!("HTTP Error {}: {}", status, response_text));
        }

        let approve_response: ApproveResponse<ApproveTransactionData> =
            serde_json::from_str(&response_text)?;

        if approve_response.code == "0" {
            approve_response
                .data
                .into_iter()
                .next()
                .ok_or_else(|| eyre::eyre!("No approve transaction data returned"))
        } else {
            Err(eyre::eyre!("API Error: {}", approve_response.msg))
        }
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

        Err(eyre::eyre!(
            "Polling timed out after {} attempts: Allowance not updated",
            max_attempts
        ))
    }

    fn build_query_string(&self, params: &ApproveParams) -> Result<String> {
        let query_params = vec![
            ("chainIndex", &params.chain_index),
            ("chainId", &params.chain_id),
            ("tokenContractAddress", &params.token_contract_address),
            ("approveAmount", &params.approve_amount),
        ];

        let query = query_params
            .iter()
            .map(|(k, v)| format!("{}={}", k, urlencoding::encode(v)))
            .collect::<Vec<_>>()
            .join("&");

        Ok(query)
    }
}
