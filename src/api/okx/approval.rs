use crate::api::okx::config::OkxConfig;
use crate::config::okx_base_url;
use crate::utils::signer::Signer;
use alloy::primitives::{Address, B256, U256, Bytes};
use alloy::providers::{Provider, ProviderBuilder};
use alloy::rpc::types::TransactionRequest;
use alloy::sol;
use eyre::Result;
use reqwest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

sol! {
  #[sol(rpc)]
  interface IERC20 {
    function allowance(address owner, address spender) external view returns (uint256);
  }
}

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
    base_url: String,
}

impl ApprovalManager {
    pub fn new() -> Self {
        Self {
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
            base_url: okx_base_url(),
        }
    }

    /// Approves the token if necessary
    /// Returns the transaction hash if approval was sent, or None if allowance is already sufficient.
    ///
    /// # Parameters
    /// - `rpc_url`: The RPC URL for the chain (e.g., "https://eth.llamarpc.com" for Ethereum mainnet).
    /// - `chain_id`: The chain ID (e.g., "1" for Ethereum mainnet).
    /// - `token_address`: The token contract address.
    /// - `amount`: The amount to approve (as U256).
    pub async fn approve_token(
        &self,
        rpc_url: &str,
        chain_id: String,
        token_address: Address,
        amount: U256,
    ) -> Result<Option<B256>> {
        // Get approve tx data
        let approve_data = self
            .get_approve_transaction(chain_id, token_address, &amount.to_string())
            .await?;

        // Get spender address
        let spender: Address = approve_data.dex_contract_address.parse()?;

        // Parse calldata
        let calldata: Bytes = approve_data.data.parse()?;

        // Create signer and derive wallet address
        let signer = Signer::new();
        let wallet_address = signer.wallet_address;

        // Create plain provider for checks and estimates (no wallet neeeded)
        let plain_provider = ProviderBuilder::new().connect_http(rpc_url.parse()?);

        // Check current allowance
        let current_allowance =
            Self::check_allowance(&plain_provider, token_address, wallet_address, spender).await?;
        if current_allowance >= amount {
            println!("Sufficent allowance already exists");
            return Ok(None);
        }
        println!("Insufficient allowance, approving tokens...");

        // Estimate gas limit
        let tx_for_gas_estimate = TransactionRequest::default()
            .from(wallet_address)
            .to(token_address)
            .input(calldata.clone().into())
            .value(U256::ZERO);
        let gas_limit = plain_provider
            .estimate_gas(tx_for_gas_estimate)
            .await?;

        // Get current gas price
        let gas_price = plain_provider.get_gas_price().await?;

        // Get current nonce
        let nonce = plain_provider
            .get_transaction_count(wallet_address)
            .await?;
        
        // Create signed provider for sending
        let signed_provider = ProviderBuilder::new()
            .wallet(signer.signing_key)
            .connect_http(rpc_url.parse()?);
        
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
        
        Ok(Some(receipt.transaction_hash))
    }

    async fn check_allowance(
        provider: impl Provider,
        token_address: Address,
        wallet_address: Address,
        spender_address: Address,
    ) -> Result<U256> {
        let token_contract = IERC20::new(token_address, &provider);
        let allowance = token_contract
            .allowance(wallet_address, spender_address)
            .call()
            .await?;

        Ok(allowance)
    }

    async fn get_approve_transaction(
        &self,
        chain_id: String,
        token_address: Address,
        amount: &str,
    ) -> Result<ApproveTransactionData> {
        let path = "dex/aggregator/approve-transaction";
        let request_path = format!("/api/v5/{}", path);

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

        let url = format!("{}{}", self.base_url, path);

        let response = self
            .client
            .get(&url)
            .query(&params)
            .headers(self.headers_to_reqwest(headers)?)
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

    fn headers_to_reqwest(
        &self,
        headers: HashMap<String, String>,
    ) -> Result<reqwest::header::HeaderMap> {
        let mut header_map = reqwest::header::HeaderMap::new();

        for (key, value) in headers {
            let header_name = reqwest::header::HeaderName::from_bytes(key.as_bytes())?;
            let header_value = reqwest::header::HeaderValue::from_str(&value)?;
            header_map.insert(header_name, header_value);
        }

        Ok(header_map)
    }
}
