use crate::chains::base::addresses::tokens;
use crate::config::base_wcc_rpc_url;
use crate::protocol::uniswap_v2::UniV2Pair;
use alloy::{
    primitives::{Log, U256},
    providers::{Provider, ProviderBuilder, WsConnect},
    rpc::types::{BlockNumberOrTag, Filter},
    sol,
    sol_types::SolEvent,
};
use eyre::Result;
use futures_util::stream::StreamExt;

sol!(
  #[derive(Debug)]
  event Sync(uint112 reserve0, uint112 reserve1);
);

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

    // Filter for sync events only
    let pair_address = tokens::WETH_USDC_PAIR_ADDRESS;
    let filter = Filter::new()
        .address(pair_address)
        .event("Sync(uint112,uint112)")
        .from_block(BlockNumberOrTag::Latest);

    // Subscribe to logs
    println!("Listening for events...");
    let sub = provider.subscribe_logs(&filter).await?;
    let mut stream = sub.into_stream();

    while let Some(log) = stream.next().await {
        // TODO: Update reserves based on log data
        // Parse the log data to get the reserves
        println!("--------------------------------------");
        let logs_decode = log.log_decode::<Sync>()?;
        println!("Log Decode: {logs_decode:?}");
        
        println!("--------------------------------------");
        let logs_inner = log.clone().into_inner();
        println!("Log inner: {logs_inner:?}");
        
        println!("--------------------------------------");
        let logs_data = log.data();
        println!("Log data: {logs_data:?}");
        
        println!("--------------------------------------");
        let logs_decode_validate = log.log_decode_validate::<Sync>()?;
        println!("Log Decode Validate: {logs_decode_validate:?}");
        
        println!("--------------------------------------");
        let logs_topics = log.topics();
        println!("Log Topics: {logs_topics:?}");
        
        println!("--------------------------------------");
        let parsed = Sync::decode_log(&logs_inner)?;
        println!("Parsed Decode Log: {parsed:?}");
        
        println!("--------------------------------------");
        let reserve0 = parsed.data.reserve0;
        let reserve1 = parsed.data.reserve1;
        println!("Reserve0: {reserve0}");
        println!("Reserve1: {reserve1}");
        
        // Update pair reserves in UniV2Pair
        // WETH_USDC.reserve0 = reserve0_from_logs;
    }

    Ok(())
}
