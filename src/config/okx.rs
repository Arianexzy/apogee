use std::env;

use eyre::{Context, Result};
use reqwest::Url;

use crate::config::{constants::DEFAULT_OKX_BASE_URL, required_env};

/// Environment variables that indicate OKX credentials may be present.
const OKX_CREDENTIAL_ENVS: [&str; 4] = [
    "OKX_API_KEY",
    "OKX_SECRET_KEY",
    "OKX_API_PASSPHRASE",
    "OKX_PROJECT_ID",
];

#[derive(Clone)]
pub struct OkxConfig {
    pub base_url: Url,
    pub api_key: String,
    pub secret_key: String,
    pub api_passphrase: String,
    pub project_id: String,
}

impl OkxConfig {
    pub fn from_env() -> Result<Self> {
        let mut base_url =
            env::var("OKX_BASE_URL").unwrap_or_else(|_| DEFAULT_OKX_BASE_URL.to_string());
        if !base_url.ends_with('/') {
            base_url.push('/');
        }
        let base_url = base_url
            .parse::<Url>()
            .wrap_err("OKX_BASE_URL is not a valid URL")?;
        if !matches!(base_url.scheme(), "http" | "https") {
            eyre::bail!("OKX_BASE_URL must use HTTP or HTTPS");
        }

        Ok(Self {
            base_url,
            api_key: required_env("OKX_API_KEY")?,
            secret_key: required_env("OKX_SECRET_KEY")?,
            api_passphrase: required_env("OKX_API_PASSPHRASE")?,
            project_id: required_env("OKX_PROJECT_ID")?,
        })
    }

    pub fn from_env_if_configured() -> Result<Option<Self>> {
        let configured = OKX_CREDENTIAL_ENVS.iter().any(|name| {
            env::var(name)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false)
        });
        configured.then(Self::from_env).transpose()
    }
}
