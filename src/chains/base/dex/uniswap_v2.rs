use crate::chains::base::addresses::tokens;
use crate::config::base_wcc_rpc_url;
use crate::protocol::uniswap_v2::UniV2Pair;
use alloy::{
    primitives::U256,
    providers::{Provider, ProviderBuilder, WsConnect},
    rpc::types::{BlockNumberOrTag, Filter},
};
use eyre::Result;
use futures_util::stream::StreamExt;

const WETH_USDC: UniV2Pair = UniV2Pair {
    pair_address: tokens::WETH_USDC_PAIR_ADDRESS,
    token0: tokens::WETH_ADDRESS,
    token1: tokens::USDC_ADDRESS,
    reserve0: U256::ZERO,
    reserve1: U256::ZERO,
};

pub async fn subscribe_to_sync_events() -> Result<()> {
    let rpc_url = base_wcc_rpc_url();
    let ws = WsConnect::new(rpc_url);
    let provider = ProviderBuilder::new().connect_ws(ws).await?;
    println!("Provider connected to WSS");
    
    // Filter for sync events only
    let pair_address = tokens::WETH_USDC_PAIR_ADDRESS;
    let filter = Filter::new()
        .address(pair_address)
        .event("Sync(uint112,uint112)")
        .from_block(BlockNumberOrTag::Latest);

    // Subscribe to logs
    let sub = provider.subscribe_logs(&filter).await?;
    let mut stream = sub.into_stream();
    
    while let Some(log) = stream.next().await {
      println!("Sync Logs: {log:?}");
      // TODO: Update reserves based on log data
      // Parse the log data to get the reserves
      // Update pair reserves in UniV2Pair
      // WETH_USDC.reserve0 = reserve0_from_logs;
    }
    
    Ok(())
}
