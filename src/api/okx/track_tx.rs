use super::{
    client::{OkxClient, QueryStringBuilder, build_query_from_pairs},
    utils::web3::Web3Utils,
};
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

impl QueryStringBuilder for TrackTxParams {
    fn build_query_string(&self) -> Result<String> {
        Ok(build_query_from_pairs(&[
            ("chainIndex", &self.chain_index),
            ("txHash", &self.tx_hash),
        ]))
    }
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
    client: OkxClient,
    pub web3: Arc<Web3Utils>,
}

impl TrackTxManager {
    pub fn new(web3: Arc<Web3Utils>) -> Self {
        Self {
            client: OkxClient::new(),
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

            self.log_attempt(&result, attempt, max_attempts, tx_hash);

            if result.is_final() {
                self.log_final_result(&result);
                return Ok(result);
            }

            sleep(poll_interval).await;
        }

        Err(eyre::eyre!(
            "Transaction polling timed out after {} attempts",
            max_attempts
        ))
    }

    async fn track_transaction(&self, tx_hash: TxHash) -> Result<TrackTxResult> {
        let params = TrackTxParams {
            chain_index: self.web3.chain_id(),
            tx_hash: format!("{:?}", tx_hash),
        };

        let data: Option<TrackTxData> = self.client.get_optional("history", &params).await?;

        Ok(match data {
            Some(tx_data) => TrackTxResult::from_data(tx_data),
            None => TrackTxResult::not_found(),
        })
    }

    fn log_attempt(
        &self,
        result: &TrackTxResult,
        attempt: usize,
        max_attempts: usize,
        tx_hash: TxHash,
    ) {
        match result.status {
            TxStatus::NotFound => {
                println!(
                    "Transaction not found or still processing (Attempt {}/{})",
                    attempt, max_attempts
                );
            }
            TxStatus::Pending => {
                println!(
                    "Transaction pending: {:?} (Attempt {}/{})",
                    tx_hash, attempt, max_attempts
                );
            }
            TxStatus::Unknown(ref s) => {
                println!(
                    "Unknown status '{}' (Attempt {}/{})",
                    s, attempt, max_attempts
                );
            }
            _ => {} // Success/Failure are final states, handled elsewhere
        }
    }

    fn log_final_result(&self, result: &TrackTxResult) {
        match result.status {
            TxStatus::Success => {
                println!("Transaction successful!");
                if let Some(details) = &result.details {
                    self.log_transaction_details(details);
                }
            }
            TxStatus::Failure => {
                let binding = "Unknown reason".to_string();
                let error_msg = result
                    .details
                    .as_ref()
                    .and_then(|d| d.error_msg.as_ref())
                    .unwrap_or(&binding);
                println!("Transaction failed: {}", error_msg);
            }
            _ => {}
        }
    }

    fn log_transaction_details(&self, details: &TrackTxData) {
        if let Some(from_details) = &details.from_token_details {
            if let (Some(symbol), Some(amount)) = (&from_details.symbol, &from_details.amount) {
                println!("From: {} - Amount: {}", symbol, amount);
            }
        }

        if let Some(to_details) = &details.to_token_details {
            if let (Some(symbol), Some(amount)) = (&to_details.symbol, &to_details.amount) {
                println!("To: {} - Amount: {}", symbol, amount);
            }
        }

        if let Some(fee) = &details.tx_fee {
            println!("Transaction Fee: {}", fee);
        }
    }
}

impl TrackTxResult {
    fn from_data(tx_data: TrackTxData) -> Self {
      let binding = "unknown".to_string();
      let status_str = tx_data.status.as_ref().unwrap_or(&binding);
        let status = match status_str.as_str() {
            "pending" => TxStatus::Pending,
            "success" => TxStatus::Success,
            "failure" => TxStatus::Failure,
            other => TxStatus::Unknown(other.to_string()),
        };

        Self {
            status,
            details: Some(tx_data),
        }
    }

    fn not_found() -> Self {
        Self {
            status: TxStatus::NotFound,
            details: None,
        }
    }

    fn is_final(&self) -> bool {
        matches!(
            self.status,
            TxStatus::Success | TxStatus::Failure | TxStatus::Unknown(_)
        )
    }
}
