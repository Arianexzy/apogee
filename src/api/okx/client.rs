use std::{collections::HashMap, time::Duration};

use base64::{Engine as _, engine::general_purpose};
use eyre::{Context, Result};
use hmac::{Hmac, Mac};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::Sha256;

use crate::config::external_apis::OkxConfig;

#[derive(Debug, Deserialize)]
struct ApiResponse<T> {
    code: String,
    msg: String,
    data: Vec<T>,
}

#[derive(Clone)]
pub struct OkxClient {
    config: OkxConfig,
    client: reqwest::Client,
}

impl OkxClient {
    pub fn new(config: OkxConfig) -> Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .wrap_err("failed to build OKX HTTP client")?;
        Ok(Self { config, client })
    }

    pub async fn get_one<T, P>(&self, endpoint: &str, params: &P) -> Result<T>
    where
        T: DeserializeOwned,
        P: QueryStringBuilder,
    {
        let query = params.build_query_string()?;
        let path = format!("dex/aggregator/{endpoint}");
        let mut url = self
            .config
            .base_url
            .join(&path)
            .wrap_err("failed to construct OKX request URL")?;
        if !query.is_empty() {
            url.set_query(Some(&query));
        }
        let request_path = url.path().to_string();

        let (status, body) = self.send_get(url, &request_path, &query).await?;

        if !status.is_success() {
            return Err(eyre::eyre!(
                "OKX HTTP error {status}: {}",
                truncate(&body, 1_000)
            ));
        }

        let response: ApiResponse<T> = serde_json::from_str(&body).map_err(|error| {
            eyre::eyre!(
                "invalid OKX response: {error}; body: {}",
                truncate(&body, 1_000)
            )
        })?;
        if response.code != "0" {
            return Err(eyre::eyre!(
                "OKX API error {}: {}",
                response.code,
                response.msg
            ));
        }
        response
            .data
            .into_iter()
            .next()
            .ok_or_else(|| eyre::eyre!("OKX returned no data for {endpoint}"))
    }

    async fn send_get(
        &self,
        url: reqwest::Url,
        request_path: &str,
        query: &str,
    ) -> Result<(reqwest::StatusCode, String)> {
        const MAX_ATTEMPTS: u32 = 5;

        let mut attempt = 1;
        loop {
            let timestamp = crate::api::okx::utils::timestamp();
            let headers = self.signed_headers("GET", request_path, query, &timestamp)?;
            match self.client.get(url.clone()).headers(headers).send().await {
                Ok(response) => {
                    let status = response.status();
                    let body = response.text().await?;
                    if attempt < MAX_ATTEMPTS
                        && (status == reqwest::StatusCode::TOO_MANY_REQUESTS
                            || status.is_server_error())
                    {
                        retry_delay(attempt, status.as_str()).await;
                        attempt += 1;
                        continue;
                    }
                    return Ok((status, body));
                }
                Err(error) if attempt < MAX_ATTEMPTS => {
                    retry_delay(attempt, &error.to_string()).await;
                    attempt += 1;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn signed_headers(
        &self,
        method: &str,
        request_path: &str,
        query: &str,
        timestamp: &str,
    ) -> Result<HeaderMap> {
        let full_path = if query.is_empty() {
            request_path.to_string()
        } else {
            format!("{request_path}?{query}")
        };
        let message = format!("{timestamp}{method}{full_path}");
        let mut mac = Hmac::<Sha256>::new_from_slice(self.config.secret_key.as_bytes())
            .map_err(|error| eyre::eyre!("invalid OKX secret key: {error}"))?;
        mac.update(message.as_bytes());
        let signature = general_purpose::STANDARD.encode(mac.finalize().into_bytes());

        headers_to_reqwest(HashMap::from([
            ("Content-Type", "application/json".to_string()),
            ("OK-ACCESS-KEY", self.config.api_key.clone()),
            ("OK-ACCESS-SIGN", signature),
            ("OK-ACCESS-TIMESTAMP", timestamp.to_string()),
            ("OK-ACCESS-PASSPHRASE", self.config.api_passphrase.clone()),
            ("OK-ACCESS-PROJECT", self.config.project_id.clone()),
        ]))
    }
}

pub trait QueryStringBuilder {
    fn build_query_string(&self) -> Result<String>;
}

#[must_use]
pub fn build_query_from_pairs(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", urlencoding::encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn headers_to_reqwest(headers: HashMap<&str, String>) -> Result<HeaderMap> {
    let mut header_map = HeaderMap::new();
    for (key, value) in headers {
        header_map.insert(
            HeaderName::from_bytes(key.as_bytes())?,
            HeaderValue::from_str(&value)?,
        );
    }
    Ok(header_map)
}

fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

async fn retry_delay(attempt: u32, reason: &str) {
    let delay = Duration::from_millis(200 * 2_u64.pow(attempt - 1));
    tracing::warn!(attempt, ?delay, reason, "OKX GET failed; retrying");
    tokio::time::sleep(delay).await;
}

#[cfg(test)]
mod tests {
    use reqwest::Url;

    use super::*;

    fn config() -> OkxConfig {
        OkxConfig {
            base_url: Url::parse("https://example.com/api/v6/").expect("valid URL"),
            api_key: "key".to_string(),
            secret_key: "secret".to_string(),
            api_passphrase: "passphrase".to_string(),
            project_id: "project".to_string(),
        }
    }

    #[test]
    fn signs_the_exact_query_used_by_the_request() {
        let client = OkxClient::new(config()).expect("client");
        let headers = client
            .signed_headers(
                "GET",
                "/api/v6/dex/aggregator/swap",
                "chainIndex=1&amount=100",
                "2026-01-01T00:00:00.000Z",
            )
            .expect("headers");
        assert_eq!(
            headers.get("OK-ACCESS-SIGN").expect("signature"),
            "BhiIUfcg7oAk5P3NeGBfzGRANe71JBZg1svr+3mzJ5U="
        );
    }
}
