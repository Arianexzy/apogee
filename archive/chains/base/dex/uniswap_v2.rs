use crate::chains::base::addresses::{sushiswap_v2, tokens, uniswap_v2};
use crate::config::{base_http_provider, base_http_rpc_url_as_str, base_wss_provider};
use crate::protocol::uniswap_v2::{UniV2Pair, calculate_arbitrage};
use ERC20::decimalsCall;
use IUniswapV2Pair::{getReservesCall, token0Call, token1Call};
use UniswapV2Factory::allPairsCall;
use alloy::{
    primitives::{Address, U256, Uint},
    providers::{Provider, ProviderBuilder},
    rpc::types::{BlockNumberOrTag, Filter},
    sol,
    sol_types::SolEvent,
};
use eyre::Result;
use futures::future::try_join_all;
use futures_util::stream::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use std::sync::Arc;
use std::time::Instant;

sol! {
  #[sol(rpc)]
  interface IUniswapV2Pair  {
    function token0() external view returns (address);
    function token1() external view returns (address);
    function getReserves() external view returns (
      uint112 reserve0, uint112 reserve1, uint32 blockTimestampLast);
  }

  #[derive(Debug)]
    event Sync(uint112 reserve0, uint112 reserve1);

  #[sol(rpc)]
  contract UniswapV2Factory {
    address[] public allPairs;
    function allPairsLength() external view returns (uint);
  }

  #[sol(rpc)]
  contract ERC20 {
    function decimals() public view virtual  returns (uint8);
  }
}

const ETH_USD_PRICE: f64 = 3033.0;
const MIN_TVL_USD: f64 = 10_000.0;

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

    let provider = base_wss_provider().await?;
    let sushiswap_v2_pair_contract =
        IUniswapV2Pair::new(sushiswap_weth_usdc_pair.pair_address, &provider);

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
        sushiswap_weth_usdc_pair.reserve0 = U256::from(reserves.reserve0);
        sushiswap_weth_usdc_pair.reserve1 = U256::from(reserves.reserve1);

        calculate_arbitrage(&uni_v2_weth_usdc_pair, &sushiswap_weth_usdc_pair).await?;
    }

    Ok(())
}

// pub async fn get_liquid_token_pairs() -> Result<Vec<(Address, Uint<256, 4>, u64)>> {
//     let start_time = Instant::now();

//     let factory_contract_address = uniswap_v2::FACTORY_CONTRACT;
//     let provider = base_http_provider()?;

//     let uni_v2_factory_contract = UniswapV2Factory::new(factory_contract_address, &provider);
//     let all_pairs_length = uni_v2_factory_contract.allPairsLength().call().await?;

//     let mut liquid_pairs = Vec::new();

//     let target_pairs = 100;
//     let pb = add_progress_bar(target_pairs);

//     for i in 0..100 {
//         pb.set_position(i);

//         let pair_address = uni_v2_factory_contract
//             .allPairs(U256::from(i))
//             .call()
//             .await?;
//         let token_pair_contract = IUniswapV2Pair::new(pair_address, &provider);

//         // Get reserves
//         let multicall = provider
//             .multicall()
//             .add(token_pair_contract.token0())
//             .add(token_pair_contract.token1())
//             .add(token_pair_contract.getReserves());
//         let (token0, token1, reserves) = multicall.aggregate().await?;

//         let reserve0 = U256::from(reserves.reserve0);
//         let reserve1 = U256::from(reserves.reserve1);

//         // Get decimals
//         let erc20_token0 = ERC20::new(token0, &provider);
//         let erc20_token1 = ERC20::new(token1, &provider);
//         let multicall = provider
//             .multicall()
//             .add(erc20_token0.decimals())
//             .add(erc20_token1.decimals());
//         let (decimals0, decimals1) = multicall.aggregate().await?;

//         // Check that there is at least one token of each reserve
//         let reserve0_min = U256::from(10).pow(U256::from(decimals0));
//         let reserve1_min = U256::from(10).pow(U256::from(decimals1));
//         if reserve0 < reserve0_min || reserve1 < reserve1_min {
//             // Skip to the next pair
//             continue;
//         }

//         // Normalize reserves by converting from wei
//         let divisor0 = U256::from(10).pow(U256::from(decimals0));
//         let divisor1 = U256::from(10).pow(U256::from(decimals1));
//         let normalized_reserve0 = reserve0 / divisor0;
//         let normalized_reserve1 = reserve1 / divisor1;

//         let (price0_usd, price1_usd) =
//             get_approx_prices(token0, token1, normalized_reserve0, normalized_reserve1).await?;

//         let tvl_usd = normalized_reserve0 * price0_usd + normalized_reserve1 * price1_usd;

//         let all_pairs_index = i;

//         // if tvl_usd > U256::from(MIN_TVL_USD) {
//         liquid_pairs.push((pair_address, tvl_usd, all_pairs_index));
//         // }
//     }

//     pb.finish_with_message("Done checking pairs.");
//     println!("Finished in {:.2?}", start_time.elapsed());
//     Ok(liquid_pairs)
// }

pub async fn get_liquid_token_pairs() -> Result<Vec<(Address, Uint<256, 4>, u64)>> {
    let start_time = Instant::now();
    let factory_contract_address = uniswap_v2::FACTORY_CONTRACT;

    let provider = ProviderBuilder::new()
        .with_call_batching()
        .connect(base_http_rpc_url_as_str().as_str())
        .await?;

    let uni_v2_factory_contract = UniswapV2Factory::new(factory_contract_address, &provider);
    let all_pairs_length = uni_v2_factory_contract.allPairsLength().call().await?;

    let mut liquid_pairs = Vec::new();

    let target_pairs = 100;
    let pb = add_progress_bar(target_pairs);

    for i in 0..100 {
        pb.set_position(i);

        let pair_address = uni_v2_factory_contract
            .allPairs(U256::from(i))
            .call()
            .await?;
        let token_pair_contract = IUniswapV2Pair::new(pair_address, &provider);

        // Calls that will be batched
        let token0 = token_pair_contract.token0().into_transaction_request();
        let token1 = token_pair_contract.token1().into_transaction_request();
        let reserves = token_pair_contract.getReserves().into_transaction_request();

        // Batch call
        let (token0, token1, reserves) = tokio::try_join!(
            provider.call(token0).decode_resp::<token0Call>(),
            provider.call(token1).decode_resp::<token1Call>(),
            provider.call(reserves).decode_resp::<getReservesCall>(),
        )?;

        // Resolve 'Ok'
        let token0 = token0?;
        let token1 = token1?;
        let reserves = reserves?;

        let reserve0 = U256::from(reserves.reserve0);
        let reserve1 = U256::from(reserves.reserve1);

        // Initialize contracts
        let erc20_token0 = ERC20::new(token0, &provider);
        let erc20_token1 = ERC20::new(token1, &provider);

        // Calls that will be batched
        let decimals0 = erc20_token0.decimals().into_transaction_request();
        let decimals1 = erc20_token1.decimals().into_transaction_request();

        // Batch call
        let (decimals0, decimals1) = tokio::try_join!(
            provider.call(decimals0).decode_resp::<decimalsCall>(),
            provider.call(decimals1).decode_resp::<decimalsCall>(),
        )?;

        // Resolve 'Ok'
        let decimals0 = decimals0?;
        let decimals1 = decimals1?;

        // Check that there is at least one token of each reserve
        let reserve0_min = U256::from(10).pow(U256::from(decimals0));
        let reserve1_min = U256::from(10).pow(U256::from(decimals1));
        if reserve0 < reserve0_min || reserve1 < reserve1_min {
            // Skip to the next pair
            continue;
        }

        // Normalize reserves by converting from wei
        let divisor0 = U256::from(10).pow(U256::from(decimals0));
        let divisor1 = U256::from(10).pow(U256::from(decimals1));
        let normalized_reserve0 = reserve0 / divisor0;
        let normalized_reserve1 = reserve1 / divisor1;

        let (price0_usd, price1_usd) =
            get_approx_prices(token0, token1, normalized_reserve0, normalized_reserve1).await?;

        let tvl_usd = normalized_reserve0 * price0_usd + normalized_reserve1 * price1_usd;

        let all_pairs_index = i;

        // if tvl_usd > U256::from(MIN_TVL_USD) {
        liquid_pairs.push((pair_address, tvl_usd, all_pairs_index));
        // }
    }

    pb.finish_with_message("Done checking pairs.");
    println!("Finished in {:.2?}", start_time.elapsed());
    Ok(liquid_pairs)
}

pub async fn get_token_pairs_in_batch() -> Result<Vec<Address>> {
    let start_time = Instant::now();
    let factory_contract_address = uniswap_v2::FACTORY_CONTRACT;

    let provider = Arc::new(
        ProviderBuilder::new()
            .with_call_batching()
            .connect(base_http_rpc_url_as_str().as_str())
            .await?,
    );

    let uni_v2_factory_contract =
        UniswapV2Factory::new(factory_contract_address, Arc::clone(&provider));

    let pair_address_futures: Vec<_> = (0..10_000)
        .map(|i| {
            let contract = uni_v2_factory_contract.clone(); // or create a new instance
            tokio::spawn(async move { contract.allPairs(U256::from(i)).call().await })
        })
        .collect();

    // Wait for all the spawned tasks to complete
    let pair_addresses: Vec<Address> = futures::future::try_join_all(pair_address_futures)
        .await?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;

    println!("Finished in {:.2?}", start_time.elapsed());
    
    Ok(pair_addresses)
}

async fn get_approx_prices(
    token0: Address,
    token1: Address,
    norm_res0: U256,
    norm_res1: U256,
) -> Result<(U256, U256)> {
    match (token0, token1) {
        (weth, _) if weth == tokens::WETH_ADDRESS => {
            let token1_price_in_eth = norm_res0 / norm_res1;
            Ok((
                U256::from(ETH_USD_PRICE),
                token1_price_in_eth * U256::from(ETH_USD_PRICE),
            ))
        }
        (_, weth) if weth == tokens::WETH_ADDRESS => {
            let token0_price_in_eth = norm_res1 / norm_res0;
            Ok((
                token0_price_in_eth * U256::from(ETH_USD_PRICE),
                U256::from(ETH_USD_PRICE),
            ))
        }
        (usdc, _) if usdc == tokens::USDC_ADDRESS => {
            let token1_price = norm_res0 / norm_res1;
            Ok((U256::from(1.0), U256::from(token1_price)))
        }
        (_, usdc) if usdc == tokens::USDC_ADDRESS => {
            let token0_price = norm_res1 / norm_res0;
            Ok((token0_price, U256::from(1.0)))
        }
        _ => Ok((U256::from(0.0), U256::from(0.0))), // fallback
    }
}

fn add_progress_bar(target_number: u64) -> ProgressBar {
    let pb = ProgressBar::new(target_number);
    pb.set_style(
        ProgressStyle::with_template("[{elapsed_precise}] [{wide_bar}] {pos}/{len} Pairs")
            .unwrap()
            .progress_chars("##-"),
    );
    pb
}
