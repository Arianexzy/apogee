use alloy::providers::{Provider, ProviderBuilder};
use std::env;

pub fn load_env() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();
}

pub fn base_provider() -> impl Provider {
    let rpc_url = base_rpc_url().parse().expect("Invalid BASE_RPC_URL");
    ProviderBuilder::new().connect_http(rpc_url)
}

pub fn password() -> String {
    env::var("PASSWORD").expect("PASSWORD not set in .env")
}

fn base_rpc_url() -> String {
    env::var("BASE_RPC_URL").expect("BASE_RPC_URL is not set")
}

