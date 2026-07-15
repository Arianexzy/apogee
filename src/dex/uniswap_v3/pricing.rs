use std::{collections::HashMap, time::Duration};

use alloy::primitives::Address;
use eyre::{Context, Result};
use serde::Deserialize;

#[derive(Clone)]
pub struct CoinGeckoClient {
    client: reqwest::Client,
}

impl CoinGeckoClient {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(20))
                .build()
                .wrap_err("failed to build CoinGecko HTTP client")?,
        })
    }

    pub async fn token_price_usd(
        &self,
        platform: &str,
        token: Address,
        settlement_token: Address,
    ) -> Result<Option<f64>> {
        if token == settlement_token {
            return Ok(Some(1.0));
        }

        let token_key = token.to_string().to_ascii_lowercase();
        let url = format!(
            "https://api.coingecko.com/api/v3/simple/token_price/{platform}?contract_addresses={token_key}&vs_currencies=usd"
        );
        let response = self
            .client
            .get(url)
            .header("User-Agent", "apogee/0.1")
            .send()
            .await?;
        if !response.status().is_success() {
            return Ok(None);
        }

        let prices: HashMap<String, PriceData> = response.json().await?;
        Ok(prices.get(&token_key).map(|price| price.usd))
    }
}

#[derive(Debug, Deserialize)]
struct PriceData {
    usd: f64,
}
