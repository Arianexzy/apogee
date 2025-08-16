use super::{
    client::{OkxClient, QueryStringBuilder, build_query_from_pairs},
    utils::web3::Web3Utils,
};
use alloy::primitives::{Address, U256};
use eyre::Result;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

#[derive(Serialize)]
pub struct SwapParams {
    // TODO: Probably need to just switch this to chainIndex and see if it works without chainId.
    #[serde(rename = "chainId")]
    chain_id: String,
    #[serde(rename = "fromTokenAddress")]
    from_token: String,
    #[serde(rename = "toTokenAddress")]
    to_token: String,
    amount: String,
    #[serde(rename = "userWalletAddress")]
    wallet_address: String,
    slippage: String,
}

impl QueryStringBuilder for SwapParams {
    fn build_query_string(&self) -> Result<String> {
        Ok(build_query_from_pairs(&[
            ("chainId", &self.chain_id),
            ("fromTokenAddress", &self.from_token),
            ("toTokenAddress", &self.to_token),
            ("amount", &self.amount),
            ("userWalletAddress", &self.wallet_address),
            ("slippage", &self.slippage),
        ]))
    }
}

/// Token information (matches 'fromToken' and 'toToken').
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct TokenInfo {
    #[serde(rename = "tokenContractAddress")]
    pub token_contract_address: Option<String>,
    #[serde(rename = "tokenSymbol")]
    pub token_symbol: Option<String>,
    #[serde(rename = "tokenUnitPrice")]
    pub token_unit_price: Option<String>,
    pub decimal: Option<String>,
    #[serde(rename = "isHoneyPot")]
    pub is_honey_pot: Option<bool>,
    #[serde(rename = "taxRate")]
    pub tax_rate: Option<String>,
}

/// DEX protocol info (nested in subRouterList > dexProtocol).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct DexProtocol {
    #[serde(rename = "dexName")]
    pub dex_name: Option<String>,
    pub percent: Option<String>,
}

/// Sub-router info (nested in dexRouterList > subRouterList).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct SubRouter {
    #[serde(rename = "dexProtocol")]
    pub dex_protocol: Option<Vec<DexProtocol>>,
    #[serde(rename = "fromToken")]
    pub from_token: Option<TokenInfo>,
    #[serde(rename = "toToken")]
    pub to_token: Option<TokenInfo>,
}

/// DEX router info (nested in dexRouterList).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct DexRouter {
    pub router: Option<String>,
    #[serde(rename = "routerPercent")]
    pub router_percent: Option<String>,
    #[serde(rename = "subRouterList")]
    pub sub_router_list: Option<Vec<SubRouter>>,
}

/// Quote comparison info (nested in quoteCompareList).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct QuoteCompare {
    #[serde(rename = "dexName")]
    pub dex_name: Option<String>,
    #[serde(rename = "dexLogo")]
    pub dex_logo: Option<String>,
    #[serde(rename = "tradeFee")]
    pub trade_fee: Option<String>,
    #[serde(rename = "amountOut")]
    pub amount_out: Option<String>,
    #[serde(rename = "priceImpactPercentage")]
    pub price_impact_percentage: Option<String>,
}

/// Transaction data (matches 'tx' object).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct SwapTxData {
    pub data: Option<String>, // Calldata for the swap
    pub from: Option<String>,
    pub gas: Option<String>,
    #[serde(rename = "gasPrice")]
    pub gas_price: Option<String>,
    #[serde(rename = "maxPriorityFeePerGas")]
    pub max_priority_fee_per_gas: Option<String>,
    #[serde(rename = "maxSpendAmount")]
    pub max_spend_amount: Option<String>,
    #[serde(rename = "minReceiveAmount")]
    pub min_receive_amount: Option<String>,
    #[serde(rename = "signatureData")]
    pub signature_data: Option<Vec<String>>,
    pub slippage: Option<String>,
    pub to: Option<String>,
    pub value: Option<String>,
    // Capture extras if any
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Router result (matches 'routerResult', similar to quote data).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct RouterResult {
    #[serde(rename = "chainIndex")]
    pub chain_index: Option<String>,
    #[serde(rename = "chainId")]
    pub chain_id: Option<String>,
    #[serde(rename = "swapMode")]
    pub swap_mode: Option<String>,
    #[serde(rename = "dexRouterList")]
    pub dex_router_list: Option<Vec<DexRouter>>,
    #[serde(rename = "fromTokenAmount")]
    pub from_token_amount: Option<String>,
    #[serde(rename = "toTokenAmount")]
    pub to_token_amount: Option<String>,
    #[serde(rename = "tradeFee")]
    pub trade_fee: Option<String>,
    #[serde(rename = "estimateGasFee")]
    pub estimate_gas_fee: Option<String>,
    #[serde(rename = "priceImpactPercentage")]
    pub price_impact_percentage: Option<String>,
    #[serde(rename = "quoteCompareList")]
    pub quote_compare_list: Option<Vec<QuoteCompare>>,
    #[serde(rename = "fromToken")]
    pub from_token: Option<TokenInfo>,
    #[serde(rename = "toToken")]
    pub to_token: Option<TokenInfo>,
    // Capture unknowns like "contextSlot"
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

/// Main swap data (inner object in 'data' array).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct SwapData {
    #[serde(rename = "routerResult")]
    pub router_result: Option<RouterResult>,
    pub tx: Option<SwapTxData>,
    // Capture any extras
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

pub struct SwapManager {
    client: OkxClient,
    pub web3: Arc<Web3Utils>,
}

impl SwapManager {
    pub fn new(web3: Arc<Web3Utils>) -> Self {
        Self {
            client: OkxClient::new(),
            web3,
        }
    }

    pub async fn get_swap_transaction(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        wallet_address: Address,
        slippage: String,
    ) -> Result<SwapData> {
        let params = SwapParams {
            chain_id: self.web3.chain_id(),
            from_token: format!("{:?}", from_token),
            to_token: format!("{:?}", to_token),
            amount: amount.to_string(),
            wallet_address: format!("{:?}", wallet_address),
            slippage,
        };

        self.client.get("swap", &params).await
    }
}
