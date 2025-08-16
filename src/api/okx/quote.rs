use super::{
    client::{OkxClient, QueryStringBuilder, build_query_from_pairs},
    utils::web3::Web3Utils,
};
use alloy::primitives::{Address, U256};
use eyre::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Serialize)]
pub struct QuoteParams {
    #[serde(rename = "chainIndex")]
    chain_index: String,
    #[serde(rename = "fromTokenAddress")]
    from_token: String,
    #[serde(rename = "toTokenAddress")]
    to_token: String,
    amount: String,
    slippage: String,
}

impl QueryStringBuilder for QuoteParams {
    fn build_query_string(&self) -> Result<String> {
        Ok(build_query_from_pairs(&[
            ("chainIndex", &self.chain_index),
            ("fromTokenAddress", &self.from_token),
            ("toTokenAddress", &self.to_token),
            ("amount", &self.amount),
            ("slippage", &self.slippage),
        ]))
    }
}

/// Token information (matches 'fromToken' and 'toToken' in response).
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

/// Main quote data (matches the inner object in 'data' array).
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct QuoteData {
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
    #[serde(rename = "originToTokenAmount")]
    pub origin_to_token_amount: Option<String>, // Present in docs/example, missing here
    // Capture unknowns like "contextSlot"
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[allow(dead_code)]
pub struct QuoteManager {
    client: OkxClient,
    web3: Arc<Web3Utils>,
}

#[allow(dead_code)]
impl QuoteManager {
    pub fn new(web3: Arc<Web3Utils>) -> Self {
        Self {
            client: OkxClient::new(),
            web3,
        }
    }

    pub async fn get_swap_quote(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
        slippage: String,
    ) -> Result<QuoteData> {
        let params = QuoteParams {
            chain_index: self.web3.chain_id(),
            from_token: format!("{:?}", from_token),
            to_token: format!("{:?}", to_token),
            amount: amount.to_string(),
            slippage,
        };

        self.client.get("quote", &params).await
    }
}
