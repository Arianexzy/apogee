use crate::config::{base_http_read_provider, base_http_write_provider};
use crate::dex::base::addresses::uniswap_v3_addr;
use crate::dex::base::uniswap_v3_dex::INonfungiblePositionManager::MintParams;
use crate::dex::base::uniswap_v3_dex::TransferHelper::safeApproveCall;
use alloy::primitives::{Address, Log, Uint};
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
