use super::utils::{helpers, web3::Web3Utils};
use crate::api::okx::config::OkxConfig;
use alloy::primitives::TxHash;
use eyre::Result;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use std::{collections::HashMap, sync::Arc};
use tokio::time::sleep;

#[derive(Serialize)]
pub struct TrackTxParams {
    #[serde(rename = "chainIndex")]
    chain_index: String,
    #[serde(rename = "txHash")]
    tx_hash: String,
}

#[derive(Deserialize, Debug)]
struct TrackTxResponse {
    code: String,
    msg: String,
    data: Option<TrackTxData>,
}

/// Nested token details (matches 'fromTokenDetails' and 'toTokenDetails').
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct TokenDetails {
    pub amount: Option<String>,
    pub symbol: Option<String>,
    #[serde(rename = "tokenAddress")]
    pub token_address: Option<String>,
    // Capture any extras
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Main track tx data (matches the 'data' object).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct TrackTxData {
    #[serde(rename = "chainIndex")]
    pub chain_index: Option<String>,
    #[serde(rename = "chainId")]
    pub chain_id: Option<String>,
    #[serde(rename = "dexRouter")]
    pub dex_router: Option<String>,
    #[serde(rename = "errorMsg")]
    pub error_msg: Option<String>,
    #[serde(rename = "fromAddress")]
    pub from_address: Option<String>,
    #[serde(rename = "fromTokenDetails")]
    pub from_token_details: Option<TokenDetails>,
    #[serde(rename = "gasLimit")]
    pub gas_limit: Option<String>,
    #[serde(rename = "gasPrice")]
    pub gas_price: Option<String>,
    #[serde(rename = "gasUsed")]
    pub gas_used: Option<String>,
    pub height: Option<String>,
    #[serde(rename = "referralAmount")]
    pub referral_amount: Option<String>,
    pub status: Option<String>,
    #[serde(rename = "toAddress")]
    pub to_address: Option<String>,
    #[serde(rename = "toTokenDetails")]
    pub to_token_details: Option<TokenDetails>,
    #[serde(rename = "txFee")]
    pub tx_fee: Option<String>,
    #[serde(rename = "txHash")]
    pub tx_hash: Option<String>,
    #[serde(rename = "txTime")]
    pub tx_time: Option<String>,
    #[serde(rename = "txType")]
    pub tx_type: Option<String>,
    // Capture any extras (e.g., future fields)
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TxStatus {
    NotFound,
    Pending,
    Success,
    Failure,
    Unknown(String), // For unexpected status values
}

#[derive(Debug)]
pub struct TrackTxResult {
    pub status: TxStatus,
    pub details: Option<TrackTxData>,
}

pub struct TrackTxManager {
    config: OkxConfig,
    client: reqwest::Client,
    pub web3: Arc<Web3Utils>,
}

impl TrackTxManager {
    pub fn new(web3: Arc<Web3Utils>) -> Self {
        Self {
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
            web3,
        }
    }

    pub async fn poll_transaction_until_finalized(
        &self,
        tx_hash: TxHash,
        poll_interval: Duration,
        max_attempts: usize,
    ) -> Result<TrackTxResult> {
        for attempt in 1..=max_attempts {
            let result = self.track_transaction(tx_hash).await?;

            match result.status {
                TxStatus::NotFound => {
                    println!(
                        "Transaction not found or still processing: (Attempt {}/{})",
                        attempt, max_attempts
                    );
                }
                TxStatus::Pending => {
                    println!(
                        "Transaction is still pending: {:?} (Attempt {}/{})",
                        tx_hash, attempt, max_attempts
                    );
                }
                TxStatus::Success => {
                    println!("Transaction successful!");
                    if let Some(details) = &result.details {
                        if let Some(from_details) = &details.from_token_details {
                            if let (Some(symbol), Some(amount)) =
                                (&from_details.symbol, &from_details.amount)
                            {
                                println!("From: {} - Amount: {}", symbol, amount);
                            }
                        }
                        if let Some(to_details) = &details.to_token_details {
                            if let (Some(symbol), Some(amount)) =
                                (&to_details.symbol, &to_details.amount)
                            {
                                println!("To: {} - Amount: {}", symbol, amount);
                            }
                        }
                        if let Some(fee) = &details.tx_fee {
                            println!("Transaction Fee: {}", fee);
                        }
                    }
                    return Ok(result);
                }
                TxStatus::Failure => {
                    if let Some(details) = &result.details {
                        let error_msg = details
                            .error_msg
                            .clone()
                            .unwrap_or_else(|| "Unknown reason".to_string());
                        println!("Transaction failed: {}", error_msg);
                    }
                    return Ok(result);
                }
                TxStatus::Unknown(ref s) => {
                    println!(
                        "Unknown transaction status: {} (Attempt {}/{})",
                        s, attempt, max_attempts
                    );
                    return Ok(result);
                }
            }

            // Sleep before next poll
            sleep(poll_interval).await;
        }

        Err(eyre::eyre!(
            "Polling timed out after {} attempts: Transaction not finalized",
            max_attempts
        ))
    }
    
    async fn track_transaction(&self, tx_hash: TxHash) -> Result<TrackTxResult> {
        let path = "dex/aggregator/history";
        let request_path = format!("/api/v5/{}", path);
        let url = format!("{}{}", self.config.okx_base_url(), path);

        let params = TrackTxParams {
            chain_index: self.web3.chain_id(),
            tx_hash: format!("{:?}", tx_hash),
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
        if !status.is_success() {
            return Err(eyre::eyre!("HTTP Error {}: {}", status, response_text));
        }

        let track_response: TrackTxResponse =
            serde_json::from_str(&response_text).map_err(|e| {
                eyre::eyre!(
                    "Deserialization error: {}. Raw response: {}",
                    e,
                    response_text
                )
            })?;

        if track_response.code == "0" {
            match track_response.data {
                Some(tx_data) => {
                    let status_str = tx_data
                        .status
                        .clone()
                        .unwrap_or_else(|| "unknown".to_string());
                    let tx_status = match status_str.as_str() {
                        "pending" => TxStatus::Pending,
                        "success" => TxStatus::Success,
                        "failure" => TxStatus::Failure,
                        other => TxStatus::Unknown(other.to_string()),
                    };
                    Ok(TrackTxResult {
                        status: tx_status,
                        details: Some(tx_data),
                    })
                }
                None => Ok(TrackTxResult {
                    status: TxStatus::NotFound,
                    details: None,
                }),
            }
        } else {
            Err(eyre::eyre!("API Error: {}", track_response.msg))
        }
    }


    fn build_query_string(&self, params: &TrackTxParams) -> Result<String> {
        let query_params = vec![
            ("chainIndex", &params.chain_index),
            ("txHash", &params.tx_hash),
        ];

        let query = query_params
            .iter()
            .map(|(k, v)| format!("{}={}", k, urlencoding::encode(v)))
            .collect::<Vec<_>>()
            .join("&");

        Ok(query)
    }
}
