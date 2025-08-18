use std::env;

#[derive(Debug, Clone)]
pub struct Okx {
    pub base_url: String,
    pub api_key: String,
    pub secret_key: String,
    pub api_passphrase: String,
    pub project_id: String,
}

impl Okx {
    pub fn from_env() -> Self {
        let base_url = env::var("OKX_BASE_URL").expect("OKX_BASE_URL is not set");

        let api_key = env::var("OKX_API_KEY").expect("OKX_API_KEY is not set");

        let secret_key = env::var("OKX_SECRET_KEY").expect("OKX_SECRET_KEY is not set");

        let api_passphrase = env::var("OKX_API_PASSPHRASE").expect("OKX_API_PASSPHRASE is not set");

        let project_id = env::var("OKX_PROJECT_ID").expect("OKX_PROJECT_ID is not set");

        Self {
            base_url,
            api_key,
            secret_key,
            api_passphrase,
            project_id,
        }
    }
}
