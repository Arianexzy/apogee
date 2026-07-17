use std::{env, fmt};

use eyre::{Context, Result};
use reqwest::Url;

use crate::config::{constants::DEFAULT_THE_GRAPH_GATEWAY_URL, required_env};

/// Settings for authenticated The Graph gateway queries.
///
/// Loaded only by research / discovery paths — not by help, risk, or keystore.
#[derive(Clone)]
pub struct TheGraphConfig {
    pub gateway_url: Url,
    pub api_key: String,
}

impl TheGraphConfig {
    pub fn from_env() -> Result<Self> {
        Self::from_parts(
            env::var("THE_GRAPH_GATEWAY_URL")
                .unwrap_or_else(|_| DEFAULT_THE_GRAPH_GATEWAY_URL.to_string()),
            required_env("THE_GRAPH_API_KEY")?,
        )
    }

    /// Build config from explicit values (tests and non-env call sites).
    pub fn from_parts(gateway_url: impl AsRef<str>, api_key: impl Into<String>) -> Result<Self> {
        let mut gateway_url = gateway_url.as_ref().trim().to_string();
        if gateway_url.is_empty() {
            eyre::bail!("THE_GRAPH_GATEWAY_URL is empty");
        }
        if !gateway_url.ends_with('/') {
            gateway_url.push('/');
        }
        let gateway_url = gateway_url
            .parse::<Url>()
            .wrap_err("THE_GRAPH_GATEWAY_URL is not a valid URL")?;
        if !matches!(gateway_url.scheme(), "http" | "https") {
            eyre::bail!("THE_GRAPH_GATEWAY_URL must use HTTP or HTTPS");
        }

        let api_key = api_key.into();
        if api_key.trim().is_empty() {
            eyre::bail!("THE_GRAPH_API_KEY is empty");
        }

        Ok(Self {
            gateway_url,
            api_key,
        })
    }
}

impl fmt::Debug for TheGraphConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TheGraphConfig")
            .field("gateway_url", &self.gateway_url.as_str())
            .field("api_key", &"[redacted]")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_default_gateway_shape() {
        let config = TheGraphConfig::from_parts(DEFAULT_THE_GRAPH_GATEWAY_URL, "test-key")
            .expect("valid config");
        assert_eq!(config.gateway_url.as_str(), DEFAULT_THE_GRAPH_GATEWAY_URL);
        assert!(config.gateway_url.as_str().ends_with('/'));
    }

    #[test]
    fn normalizes_trailing_slash() {
        let config =
            TheGraphConfig::from_parts("https://gateway.thegraph.com/api/subgraphs/id", "test-key")
                .expect("valid config");
        assert!(config.gateway_url.as_str().ends_with('/'));
    }

    #[test]
    fn rejects_empty_api_key() {
        let error =
            TheGraphConfig::from_parts(DEFAULT_THE_GRAPH_GATEWAY_URL, "  ").expect_err("empty key");
        assert!(format!("{error:#}").contains("THE_GRAPH_API_KEY"));
    }

    #[test]
    fn rejects_non_http_scheme() {
        let error =
            TheGraphConfig::from_parts("ftp://example.com/", "test-key").expect_err("bad scheme");
        assert!(format!("{error:#}").contains("HTTP or HTTPS"));
    }

    #[test]
    fn debug_redacts_api_key() {
        let secret = "super-secret-graph-key-xyz";
        let config =
            TheGraphConfig::from_parts(DEFAULT_THE_GRAPH_GATEWAY_URL, secret).expect("config");
        let debug = format!("{config:?}");
        assert!(debug.contains("[redacted]"));
        assert!(!debug.contains(secret));
    }
}
