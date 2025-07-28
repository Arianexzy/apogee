use crate::config::base_http_provider;
use crate::dex::base::addresses::uniswap_v3_addr;
use alloy::sol;
use eyre::Result;

sol! {
  #[sol(rpc)]
  interface IUniswapV3Pool {
    function slot0()
        external
        view
        returns (
            uint160 sqrtPriceX96,
            int24 tick,
            uint16 observationIndex,
            uint16 observationCardinality,
            uint16 observationCardinalityNext,
            uint8 feeProtocol,
            bool unlocked
        );

    function fee() external view returns (uint24);
    function liquidity() external view returns (uint128);
  }
}

pub async fn check_pair_data() -> Result<()> {
    let provider = base_http_provider()?;

    let pool_contract = IUniswapV3Pool::new(uniswap_v3_addr::ZORA_USDC_PAIR_ADDRESS, &provider);

    let slot0 = pool_contract.slot0().call().await?;
    let fee = pool_contract.fee().call().await?;
    let liquidity = pool_contract.liquidity().call().await?;

    println!("Current tick: {}", slot0.tick);
    println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
    println!("Current Fee Tier: {}", fee);
    println!("Current Liquidity: {}", liquidity);

    Ok(())
}
