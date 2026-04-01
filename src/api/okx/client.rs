use crate::api::okx::utils::{config::OkxConfig, helpers};
use eyre::Result;
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Deserialize)]
struct ApiResponse<T> {
    code: String,
    msg: String,
    data: Vec<T>,
}

pub struct OkxClient {
    config: OkxConfig,
    client: reqwest::Client,
}

impl OkxClient {
    pub fn new() -> Self {
        Self {
            config: OkxConfig::new(),
            client: reqwest::Client::new(),
        }
    }

    pub async fn get<T, P>(&self, endpoint: &str, params: &P) -> Result<T>
    where
        T: DeserializeOwned,
        P: QueryStringBuilder,
    {
        let raw_response = self.send_request(endpoint, params).await?;

        let api_response: ApiResponse<T> = serde_json::from_str(&raw_response).map_err(|e| {
            eyre::eyre!(
                "Deserialization error: {}. Raw response: {}",
                e,
                raw_response
            )
        })?;

        if api_response.code == "0" {
            api_response
                .data
                .into_iter()
                .next()
                .ok_or_else(|| eyre::eyre!("No data returned from {}", endpoint))
        } else {
            Err(eyre::eyre!("API Error: {}", api_response.msg))
        }
    }

    pub async fn get_optional<T, P>(&self, endpoint: &str, params: &P) -> Result<Option<T>>
    where
        T: DeserializeOwned,
        P: QueryStringBuilder,
    {
        #[derive(Deserialize)]
        struct OptionalResponse<T> {
            code: String,
            msg: String,
            data: Option<T>,
        }

        let raw_response = self.send_request(endpoint, params).await?;

        let api_response: OptionalResponse<T> =
            serde_json::from_str(&raw_response).map_err(|e| {
                eyre::eyre!(
                    "Deserialization error: {}. Raw response: {}",
                    e,
                    raw_response
                )
            })?;

        if api_response.code == "0" {
            Ok(api_response.data)
        } else {
            Err(eyre::eyre!("API Error: {}", api_response.msg))
        }
    }

    async fn send_request<P>(&self, endpoint: &str, params: &P) -> Result<String>
    where
        P: QueryStringBuilder,
    {
        let path = format!("dex/aggregator/{}", endpoint);
        let request_path = format!("/api/v6/{}", path);
        let base_url = format!("{}{}", self.config.base_url, path);

        let query_string = params.build_query_string()?;
        let headers = self
            .config
            .get_headers("GET", &request_path, Some(&query_string))?;

        // Use the SAME query string for both signature and request
        let url = if query_string.is_empty() {
            base_url
        } else {
            format!("{}?{}", base_url, query_string)
        };

        let response = self
            .client
            .get(&url)
            .headers(helpers::headers_to_reqwest(headers)?)
            .send()
            .await?;

        let status = response.status();
        let response_text = response.text().await?;

        if !status.is_success() {
            return Err(eyre::eyre!("HTTP Error {}: {}", status, response_text));
        }

        Ok(response_text)
    }
}

pub trait QueryStringBuilder {
    fn build_query_string(&self) -> Result<String>;
}

pub fn build_query_from_pairs(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", k, urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}
