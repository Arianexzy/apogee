use crate::api::okx::config::OkxConfig;
use crate::config::{base_chain_id, base_http_read_provider, okx_base_url};
use crate::utils::signer;
use alloy::primitives::{Address, U256};
use alloy::providers::Provider;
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

#[derive(Deserialize)]
pub struct ApproveTransactionData {
    pub data: String,
    #[serde(rename = "dexContractAddress")]
    pub dex_contract_address: String,
    #[serde(rename = "gasLimit")]
    pub gas_limit: String,
    #[serde(rename = "gasPrice")]
    pub gas_price: String,
}

struct Aggregator {
    base_url: String,
    config: OkxConfig,
    client: reqwest::Client,
}

impl Aggregator {
    pub fn new() -> Self {
        Self {
            base_url: okx_base_url(),
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
        }
    }

    pub fn base_chain_id() -> String {
        base_chain_id()
    }

    pub async fn check_allowance(
        token_address: Address,
        wallet_address: Address,
        spender_address: Address,
    ) -> Result<U256> {
        let provider = base_http_read_provider()?;
        let token_contract = IERC20::new(token_address, &provider);
        let allowance = token_contract
            .allowance(wallet_address, spender_address)
            .call()
            .await?;

        Ok(allowance)
    }

    pub async fn get_approve_transaction(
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

        let approve_response: ApproveResponse<ApproveTransactionData> = response.json().await?;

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

        Ok(format!("?{}", query))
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

struct Swap {
    token0: Address,
    token1: Address,
    swap_token0_amount: String,
    slippage: String,
}
