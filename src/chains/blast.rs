use crate::config::blast_rpc_url;
use alloy::providers::{Provider, ProviderBuilder};

pub fn blast_provider() -> impl Provider {
    let rpc_url = blast_rpc_url().parse().expect("Invalid BLAST_RPC_URL");
    ProviderBuilder::new().connect_http(rpc_url)
}

pub fn blast_chain_id() -> u64 {
    81457
}
