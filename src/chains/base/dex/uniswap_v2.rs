use crate::chains::base::addresses::{sushiswap_v2, tokens, uniswap_v2};
use crate::config::base_wcc_rpc_url;
use crate::protocol::uniswap_v2::{UniV2Pair, calculate_arbitrage};
use alloy::{
    primitives::U256,
    providers::{Provider, ProviderBuilder, WsConnect},
    rpc::types::{BlockNumberOrTag, Filter},
    sol,
    sol_types::SolEvent,
};
use eyre::Result;
use futures_util::stream::StreamExt;

sol! {
  #[derive(Debug)]
  event Sync(uint112 reserve0, uint112 reserve1);
}

sol! {
  #[sol(rpc)]
  contract UniswapV2Pair  {
    function getReserves() public view returns (
      uint112 _reserve0, uint112 _reserve1, uint32 _blockTimestampLast
    );
  }
}

pub async fn arb_test() -> Result<()> {
    let mut uni_v2_weth_usdc_pair = UniV2Pair {
        pair_address: uniswap_v2::WETH_USDC_PAIR_ADDRESS,
        token0: tokens::WETH_ADDRESS,
        token1: tokens::USDC_ADDRESS,
        reserve0: U256::ZERO,
        reserve1: U256::ZERO,
    };

    let mut sushiswap_weth_usdc_pair = UniV2Pair {
        pair_address: sushiswap_v2::WETH_USDC_PAIR_ADDRESS,
        token0: tokens::WETH_ADDRESS,
        token1: tokens::USDC_ADDRESS,
        reserve0: U256::ZERO,
        reserve1: U256::ZERO,
    };

    let rpc_url = base_wcc_rpc_url();
    let ws = WsConnect::new(rpc_url);
    let provider = ProviderBuilder::new().connect_ws(ws).await?;
    let sushiswap_v2_pair_contract =
        UniswapV2Pair::new(sushiswap_weth_usdc_pair.pair_address, &provider);

    // Filter for sync events only
    let pair_address = uni_v2_weth_usdc_pair.pair_address;
    let filter = Filter::new()
        .address(pair_address)
        .event("Sync(uint112,uint112)")
        .from_block(BlockNumberOrTag::Latest);

    // Subscribe to logs
    println!("Listening for events...");
    let sub = provider.subscribe_logs(&filter).await?;
    let mut stream = sub.into_stream();

    while let Some(log) = stream.next().await {
        // Set uniswap reserves
        let parsed = Sync::decode_log(&log.into_inner())?;
        uni_v2_weth_usdc_pair.reserve0 = U256::from(parsed.data.reserve0);
        uni_v2_weth_usdc_pair.reserve1 = U256::from(parsed.data.reserve1);
        
        // Set sushiswap reserves
        let reserves = sushiswap_v2_pair_contract.getReserves().call().await?;
        sushiswap_weth_usdc_pair.reserve0 = U256::from(reserves._reserve0);
        sushiswap_weth_usdc_pair.reserve1 = U256::from(reserves._reserve1);
        
        calculate_arbitrage(&uni_v2_weth_usdc_pair, &sushiswap_weth_usdc_pair).await?;
    }

    Ok(())
}
