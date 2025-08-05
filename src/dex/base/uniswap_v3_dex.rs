use crate::config::{base_http_read_provider, base_http_write_provider, get_apogee_wallet_address};
use crate::dex::base::addresses::uniswap_v3_addr;
use crate::dex::base::uniswap_v3_dex::{
    INonfungiblePositionManager::{INonfungiblePositionManagerInstance, MintParams},
    TransferHelper::safeApproveCall,
};
use alloy::primitives::{Address, Log, U256, Uint};
use alloy::providers::Provider;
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

  #[sol(rpc)]
  interface INonfungiblePositionManager {
    #[derive(Debug)]
    struct MintParams {
        address token0;
        address token1;
        uint24 fee;
        int24 tickLower;
        int24 tickUpper;
        uint256 amount0Desired;
        uint256 amount1Desired;
        uint256 amount0Min;
        uint256 amount1Min;
        address recipient;
        uint256 deadline;
    }

    function mint(MintParams calldata params)
        external
        payable
        returns (
            uint256 tokenId,
            uint128 liquidity,
            uint256 amount0,
            uint256 amount1
        );

    function positions(uint256 tokenId)
      external
      view
      returns (
        uint96 nonce,
        address operator,
        address token0,
        address token1,
        uint24 fee,
        int24 tickLower,
        int24 tickUpper,
        uint128 liquidity,
        uint256 feeGrowthInside0LastX128,
        uint256 feeGrowthInside1LastX128,
        uint128 tokensOwed0,
        uint128 tokensOwed1
      );

    #[derive(Debug)]
    struct DecreaseLiquidityParams {
        uint256 tokenId;
        uint128 liquidity;
        uint256 amount0Min;
        uint256 amount1Min;
        uint256 deadline;
    }

    #[derive(Debug)]
    function decreaseLiquidity(DecreaseLiquidityParams calldata params)
        external
        payable
        returns (
          uint256 amount0, uint256 amount1
        );

    #[derive(Debug)]
    struct CollectParams {
        uint256 tokenId;
        address recipient;
        uint128 amount0Max;
        uint128 amount1Max;
    }

    #[derive(Debug)]
    function collect(CollectParams calldata params) external payable returns (uint256 amount0, uint256 amount1);

    function burn(uint256 tokenId) external payable;
  }

  library TransferHelper {
    function safeApprove(
        address token,
        address to,
        uint256 value
    ) internal;
  }
}

pub async fn check_pair_data() -> Result<()> {
    let provider = base_http_read_provider()?;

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

pub async fn open_liquidity_position(params: MintParams) -> Result<()> {
    let provider = base_http_write_provider()?;
    let position_manager =
        INonfungiblePositionManager::new(uniswap_v3_addr::NONFUNGIBLE_POSITION_MANAGER, &provider);

    // Approve token transfer to position manager
    approve_transfer_to_nfpm(params.token0, params.amount0Desired).await;
    approve_transfer_to_nfpm(params.token1, params.amount1Desired).await;

    let tx = position_manager
        .mint(params)
        .send()
        .await?
        .get_receipt()
        .await?;

    // TODO: Decode logs from tx to get the return values from mint()

    // TODO: Refund any remaining token values that were not added to the LP

    Ok(())
}

async fn approve_transfer_to_nfpm(token: Address, value: Uint<256, 4>) {
    // I actually don't know how this is gonna work without the provider signing off on it
    TransferHelper::TransferHelperCalls::safeApprove(safeApproveCall {
        token: token,
        to: uniswap_v3_addr::NONFUNGIBLE_POSITION_MANAGER,
        value: value,
    });
}

pub async fn rebalancer(token_id: U256) -> Result<()> {
    // Get position info from the NFT
    // let provider = base_http_write_provider()?;
    let provider = base_http_read_provider()?;
    let nfpm =
        INonfungiblePositionManager::new(uniswap_v3_addr::NONFUNGIBLE_POSITION_MANAGER, &provider);
    let position = nfpm.positions(token_id).call().await?;

    // Get token addresses
    let token0 = position.token0;
    let token1 = position.token1;

    // Get ticks from position
    let tick_lower = position.tickLower;
    let tick_upper = position.tickUpper;

    // Get fees owed for each token
    let tokens_owed_0 = position.tokensOwed0;
    let tokens_owed_1 = position.tokensOwed1;

    println!("token0: {token0}");
    println!("token1: {token1}");
    println!("Lower tick: {tick_lower}");
    println!("Upper tick: {tick_upper}");
    println!("Tokens Owned 0: {tokens_owed_0}");
    println!("Tokens Owned 1: {tokens_owed_1}");

    close_position(nfpm, token_id).await?;

    loop {
        // Loop and Check if the position is within range
        // If position is active, run a loop that checks the latest tick.
        // If the latest tick is below range, close the position and sell the shitcoin
        // if position is closed, do i need to "collect" the fees? Do i need to collect before closing the position?
        // If position is closed, then all loops need to be broken and function needs to stop
        // If the latest tick is above range, go back to checking if it is in range
        break;
    }

    Ok(())
}

async fn close_position(
    nfpm: INonfungiblePositionManagerInstance<&impl Provider>,
    token_id: U256,
) -> Result<()> {
    let positions = nfpm.positions(token_id).call().await?;
    let liquidity = positions.liquidity;

    // Remove all liquidity
    let amount0_min = U256::ZERO;
    let amount1_min = U256::ZERO;
    decrease_liquidity(&nfpm, token_id, liquidity, amount0_min, amount1_min).await?;

    collect_fees(&nfpm, token_id).await?;
    
    // TODO: Also need to sell the shitcoin so as to not bag hold it
    
    
    Ok(())
}

async fn decrease_liquidity(
    nfpm: &INonfungiblePositionManagerInstance<&impl Provider>,
    token_id: U256,
    liquidity: u128,
    amount0_min: U256,
    amount1_min: U256,
) -> Result<()> {
    if liquidity == 0 {
        println!("No liquidity to withdraw");
        return Ok(());
    }

    let deadline = U256::from(chrono::Utc::now().timestamp() + 60); // 1min deadline

    let decrease_params = INonfungiblePositionManager::DecreaseLiquidityParams {
        tokenId: token_id,
        liquidity,
        amount0Min: amount0_min,
        amount1Min: amount1_min,
        deadline,
    };

    let tx1 = nfpm
        .decreaseLiquidity(decrease_params)
        // .send()
        .call()
        .await?;
    // .get_receipt()
    // .await?;

    println!("Liquidity Removed: {:?}", tx1);
    Ok(())
}

async fn collect_fees(
    nfpm: &INonfungiblePositionManagerInstance<&impl Provider>,
    token_id: U256,
) -> Result<()> {
    let collect_params = INonfungiblePositionManager::CollectParams {
        tokenId: token_id,
        recipient: get_apogee_wallet_address(),
        amount0Max: u128::MAX.into(),
        amount1Max: u128::MAX.into(),
    };

    let tx2 = nfpm
        .collect(collect_params)
        // .send()
        .call()
        .await?;
    // .get_receipt()
    // .await?;

    println!("Collected Fees + withdrawn liquidity: {:?}", tx2);
    Ok(())
}
