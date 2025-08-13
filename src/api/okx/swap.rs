use crate::api::okx::config::OkxConfig;
use crate::config::okx_base_url;
use crate::utils::signer::Signer;
use alloy::primitives::{Address, U256};
use eyre::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize)]
pub struct SwapParams {
    #[serde(rename = "chainId")]
    chain_id: String,
    #[serde(rename = "fromTokenAddress")]
    from_token: String,
    #[serde(rename = "toTokenAddress")]
    to_token: String,
    amount: String,
    slippage: String,
}

#[derive(Deserialize, Debug)]
struct QuoteResponse<T> {
    code: String,
    msg: String,
    data: Vec<T>,
}

/// Token information (matches 'fromToken' and 'toToken' in response).
#[derive(Deserialize, Debug)]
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
pub struct DexProtocol {
    #[serde(rename = "dexName")]
    pub dex_name: Option<String>,
    pub percent: Option<String>,
}

/// Sub-router info (nested in dexRouterList > subRouterList).
#[derive(Deserialize, Debug)]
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
pub struct DexRouter {
    pub router: Option<String>,
    #[serde(rename = "routerPercent")]
    pub router_percent: Option<String>,
    #[serde(rename = "subRouterList")]
    pub sub_router_list: Option<Vec<SubRouter>>,
}

/// Quote comparison info (nested in quoteCompareList).
#[derive(Deserialize, Debug)]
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

pub struct SwapManager {
    config: OkxConfig,
    client: reqwest::Client,
    base_url: String,
}

impl SwapManager {
    pub fn new() -> Self {
        Self {
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
            base_url: okx_base_url(),
        }
    }

    pub async fn get_swap_quote(
        &self,
        chain_id: String,
        from_token: Address,
        to_token: Address,
        amount: U256,
        slippage: String,
    ) -> Result<QuoteData> {
        let path = "dex/aggregator/quote";
        let request_path = format!("/api/v5/{}", path);
        let url = format!("{}{}", self.base_url, path);

        let params = SwapParams {
            chain_id,
            from_token: format!("{:?}", from_token),
            to_token: format!("{:?}", to_token),
            amount: amount.to_string(),
            slippage,
        };

        let query_string = self.build_query_string(&params)?;

        let headers = self
            .config
            .get_headers("GET", &request_path, Some(&query_string))?;

        let response = self
            .client
            .get(&url)
            .query(&params)
            .headers(self.headers_to_reqwest(headers)?)
            .send()
            .await?;

        let status = response.status();
        let response_text = response.text().await?;
        if !status.is_success() {
            return Err(eyre::eyre!("HTTP Error {}: {}", status, response_text));
        }

        let quote_response: QuoteResponse<QuoteData> = serde_json::from_str(&response_text)
            .map_err(|e| {
                eyre::eyre!(
                    "Deserialization error: {}. Raw response: {}",
                    e,
                    response_text
                )
            })?;

        if quote_response.code == "0" {
            quote_response
                .data
                .into_iter()
                .next()
                .ok_or_else(|| eyre::eyre!("No quote data returned"))
        } else {
            Err(eyre::eyre!("API Error: {}", quote_response.msg))
        }
    }

    fn build_query_string(&self, params: &SwapParams) -> Result<String> {
        let query_params = vec![
            ("chainId", &params.chain_id),
            ("fromTokenAddress", &params.from_token),
            ("toTokenAddress", &params.to_token),
            ("amount", &params.amount),
            ("slippage", &params.slippage),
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
