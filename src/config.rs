use std::env;

pub fn load_env() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();
}

pub fn base_rpc_url() -> String {
    env::var("BASE_RPC_URL").expect("BASE_RPC_URL is not set")
}

pub fn blast_rpc_url() -> String {
    env::var("BLAST_RPC_URL").expect("BLAST_RPC_URL is not set")
}

pub fn ethereum_rpc_url() -> String {
    env::var("ETHEREUM_RPC_URL").expect("ETHEREUM_RPC_URL is not set")
}

pub fn password() -> String {
    env::var("PASSWORD").expect("PASSWORD not set in .env")
}
