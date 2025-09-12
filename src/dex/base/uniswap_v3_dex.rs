use std::thread::current;

use crate::api::okx::aggregator::Aggregator;
use crate::config::app::AppConfig;
use crate::config::chains::base::BaseNetwork;
use crate::dex::base::addresses::{self, ETH_ADDRESS, USDC_ADDRESS};
use crate::dex::base::uniswap_v3_dex::INonfungiblePositionManager::{
    INonfungiblePositionManagerInstance, MintParams,
};
use alloy::primitives::aliases::I24;
use INonfungiblePositionManager::{Collect, DecreaseLiquidity};
use alloy::primitives::{Address, Signed, B256, U256};
use alloy::providers::Provider;
use alloy::sol;
use eyre::{Result, bail, eyre};
use op_alloy_network::Optimism;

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

    #[derive(Debug)]
    event DecreaseLiquidity(
       uint256 indexed tokenId, uint128 liquidity, uint256 amount0, uint256 amount1);

    #[derive(Debug)]
    event Collect(
      uint256 indexed tokenId, address recipient, uint256 amount0, uint256 amount1);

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

  #[sol(rpc)]
  interface IERC20 {
    function balanceOf(address account) external view returns (uint256);
    function decimals() public view virtual  returns (uint8);
    function approve(address spender, uint256 amount) external returns (bool);
  }
}

type NfpmInstance<P> =
    INonfungiblePositionManager::INonfungiblePositionManagerInstance<P, Optimism>;

#[derive(Debug)]
#[allow(dead_code)]
struct DecreaseLiquidityResult {
    pub tx_hash: String,
    pub amount0: U256,
    pub amount1: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug)]
#[allow(dead_code)]
struct CollectFeesResult {
    pub tx_hash: String,
    pub token0_collected: U256,
    pub token1_collected: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug, Clone)]
pub struct UniV3Manager {
    network: BaseNetwork,
    app: AppConfig,
}

impl UniV3Manager {
    pub fn new() -> Result<Self> {
        Ok(Self {
            network: BaseNetwork::from_env(),
            app: AppConfig::new()?,
        })
    }

    pub async fn check_pair_data(&self) -> Result<()> {
        let provider = self.network.http_provider().await?;

        let pool_contract = IUniswapV3Pool::new(addresses::ZORA_USDC_POOL_ADDRESS, provider);

        let slot0 = pool_contract.slot0().call().await?;
        let fee = pool_contract.fee().call().await?;
        let liquidity = pool_contract.liquidity().call().await?;

        println!("Current tick: {}", slot0.tick);
        println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
        println!("Current Fee Tier: {}", fee);
        println!("Current Liquidity: {}", liquidity);

        Ok(())
    }

    pub async fn open_liquidity_position(&self, params: MintParams) -> Result<()> {
        let provider = self.network.http_provider().await?;
        let position_manager: NfpmInstance<_> =
            INonfungiblePositionManager::new(addresses::NONFUNGIBLE_POSITION_MANAGER, &provider);

        // Approve token transfer to position manager
        self.approve_transfer_to_nfpm(&provider, params.token0, params.amount0Desired)
            .await?;
        self.approve_transfer_to_nfpm(&provider, params.token1, params.amount1Desired)
            .await?;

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

    async fn approve_transfer_to_nfpm(
        &self,
        provider: &impl Provider<Optimism>,
        token: Address,
        value: U256,
    ) -> Result<B256> {
        let token_contract = IERC20::new(token, provider);

        // Send approval transaction
        let pending_tx = token_contract
            .approve(addresses::NONFUNGIBLE_POSITION_MANAGER, value)
            .send()
            .await?;
        let receipt = pending_tx.get_receipt().await?;

        if !receipt.inner.inner.status() {
            return Err(eyre!("Approval transaction failed"));
        }

        Ok(receipt.inner.transaction_hash)
    }

    pub async fn rebalancer(&self, pool_address: Address, token_id: U256) -> Result<()> {
        // let provider = self.network.http_provider().await?;
        let provider = self.network.write_provider().await?;

        let pool_contract = IUniswapV3Pool::new(pool_address, &provider);

        let nfpm: NfpmInstance<_> =
            INonfungiblePositionManager::new(addresses::NONFUNGIBLE_POSITION_MANAGER, &provider);
        let position = nfpm.positions(token_id).call().await?;

        // Get token addresses
        let token0 = position.token0;
        let token1 = position.token1;

        // Get ticks from position
        let tick_lower = position.tickLower;
        let tick_upper: Signed<24, 1> = position.tickUpper;
        let tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;

        // TODO: Get decimals for the tokens and convert them to readable amounts

        println!("token0: {token0}");
        println!("token1: {token1}");
        println!("Lower tick: {tick_lower}");
        println!("Upper tick: {tick_upper}");
        println!("Mid tick: {tick_mid}");
        
        let mut stop_loss = tick_lower;

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;
            println!("Current Tick: {}", current_tick);

            // If the latest tick is below range, close the position and sell the shitcoin
            if current_tick <= stop_loss {
                // self.close_position(&nfpm, token_id).await?;
                break;
            }

            // If the latest tick is above range, move up the stop loss
            if current_tick >= tick_upper {
              stop_loss = tick_mid;
              println!("Stop Loss updated to tick: {}", stop_loss);
            }
            
            println!("Sleeping for 5 minutes...");
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
        }

        Ok(())
    }

    async fn close_position(
        &self,
        nfpm: &NfpmInstance<&impl Provider<Optimism>>,
        token_id: U256,
    ) -> Result<()> {
        let positions = nfpm.positions(token_id).call().await?;

        // TODO: Fix the below alert
        // ALERT! This is dangerous at the moment bc the shitcoin may not always be token0
        // The better strategy is to get both token addresses and check which is not USDC or WETH
        let shitcoin = positions.token0;

        let decrease_result = self
            .decrease_liquidity(&nfpm, token_id, positions.liquidity, U256::ZERO, U256::ZERO)
            .await?;
        if !decrease_result.success {
            return Err(eyre!(
                "Failed to decrease liquidity: {}",
                decrease_result.tx_hash
            ));
        }

        let collect_result = self.collect_fees(&nfpm, token_id).await?;
        if !collect_result.success {
            return Err(eyre!("Failed to collect fees: {}", collect_result.tx_hash));
        }

        let shitcoin_balance = self.get_shitcoin_balance(shitcoin).await?;
        if shitcoin_balance > U256::ZERO {
            self.execute_swap(shitcoin, shitcoin_balance).await?;
        }

        self.burn_nft(&nfpm, token_id).await?;

        println!(
            "Position for token ID {} has been successfully closed, liquidated, and burned.",
            token_id
        );

        Ok(())
    }

    async fn decrease_liquidity(
        &self,
        nfpm: &NfpmInstance<&impl Provider<Optimism>>,
        token_id: U256,
        liquidity: u128,
        amount0_min: U256,
        amount1_min: U256,
    ) -> Result<DecreaseLiquidityResult> {
        if liquidity == 0 {
            println!("No liquidity to withdraw");
            return Ok(DecreaseLiquidityResult {
                tx_hash: "".to_string(),
                amount0: U256::ZERO,
                amount1: U256::ZERO,
                gas_used: 0,
                success: true,
            });
        }

        let deadline = U256::from(chrono::Utc::now().timestamp() + 60); // 1min deadline

        let decrease_params = INonfungiblePositionManager::DecreaseLiquidityParams {
            tokenId: token_id,
            liquidity,
            amount0Min: amount0_min,
            amount1Min: amount1_min,
            deadline,
        };

        let pending_tx = nfpm.decreaseLiquidity(decrease_params).send().await?;
        let receipt = pending_tx.get_receipt().await?;

        let success = receipt.inner.inner.status();
        let tx_hash = format!("{:?}", receipt.inner.transaction_hash);
        let gas_used = receipt.inner.gas_used;

        let maybe_log = receipt.inner.decoded_log::<DecreaseLiquidity>();
        let Some(decrease_liquidity_log) = maybe_log else {
            bail!("Decrease Liquidity log not emitted!")
        };
        let amount0 = decrease_liquidity_log.data.amount0;
        let amount1 = decrease_liquidity_log.data.amount1;

        println!(
            "Decrease liquidity - TX: {}, Amount0: {}, Amount1: {}, Gas: {}, Success: {}",
            tx_hash, amount0, amount1, gas_used, success
        );

        Ok(DecreaseLiquidityResult {
            tx_hash,
            amount0,
            amount1,
            gas_used,
            success: true,
        })
    }

    async fn collect_fees(
        &self,
        nfpm: &NfpmInstance<&impl Provider<Optimism>>,
        token_id: U256,
    ) -> Result<CollectFeesResult> {
        let collect_params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.app.wallet_address,
            amount0Max: u128::MAX.into(),
            amount1Max: u128::MAX.into(),
        };

        let pending_tx = nfpm.collect(collect_params).send().await?;
        let receipt = pending_tx.get_receipt().await?;

        let success = receipt.inner.inner.status();
        let tx_hash = format!("{:?}", receipt.inner.transaction_hash);
        let gas_used = receipt.inner.gas_used;

        let maybe_log = receipt.inner.decoded_log::<Collect>();
        let Some(collect_log) = maybe_log else {
            bail!("Collect Fees log not emitted!")
        };
        let token0_collected = collect_log.data.amount0;
        let token1_collected = collect_log.data.amount1;

        println!(
            "Collect fees - TX: {}, Token0: {}, Token1: {}, Gas: {}, Success: {}",
            tx_hash, token0_collected, token1_collected, gas_used, success
        );

        Ok(CollectFeesResult {
            tx_hash,
            token0_collected,
            token1_collected,
            gas_used,
            success,
        })
    }

    async fn get_shitcoin_balance(&self, shitcoin: Address) -> Result<U256> {
        let provider = self.network.http_provider().await?;
        let shitcoin_contract: IERC20::IERC20Instance<_, Optimism> =
            IERC20::new(shitcoin, provider);
        Ok(shitcoin_contract
            .balanceOf(self.app.wallet_address)
            .call()
            .await?)
    }

    async fn execute_swap(&self, from_token: Address, amount: U256) -> Result<()> {
        let rpc_url = self.network.http_rpc_url.to_string();
        let chain_id = &self.network.chain_id;
        let okx_aggregator = Aggregator::new(rpc_url, chain_id.to_string())?;

        // Swap Parameters
        let native_token_address = ETH_ADDRESS;
        let to_token = USDC_ADDRESS;
        let slippage = "0.005".to_string();

        okx_aggregator
            .execute_swap(native_token_address, from_token, to_token, amount, slippage)
            .await?;

        Ok(())
    }

    async fn burn_nft(
        &self,
        nfpm: &NfpmInstance<&impl Provider<Optimism>>,
        token_id: U256,
    ) -> Result<bool> {
        const MAX_RETRIES: u32 = 3;
        const RETRY_DELAY_SECONDS: u64 = 2;

        // Blockchain needs time to update balances, so we need to check it first
        // as Uniswap burn function will revert if all three of these balances below are not zero
        for attempt in 1..=MAX_RETRIES {
            // Check position state before attempting burn
            let position = nfpm.positions(token_id).call().await?;

            if position.liquidity > 0 || position.tokensOwed0 > 0 || position.tokensOwed1 > 0 {
                println!(
                    "Attempt {}: Position not ready for burn - Liquidity: {}, TokensOwed0: {}, TokensOwed1: {}",
                    attempt, position.liquidity, position.tokensOwed0, position.tokensOwed1
                );

                if attempt < MAX_RETRIES {
                    println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                    tokio::time::sleep(tokio::time::Duration::from_secs(RETRY_DELAY_SECONDS)).await;
                    continue;
                } else {
                    return Err(eyre!(
                        "Position still not cleared after {} attempts - Liquidity: {}, TokensOwed0: {}, TokensOwed1: {}",
                        MAX_RETRIES,
                        position.liquidity,
                        position.tokensOwed0,
                        position.tokensOwed1
                    ));
                }
            }

            // Attempt to burn
            match nfpm.burn(token_id).send().await {
                Ok(pending_tx) => {
                    let receipt = pending_tx.get_receipt().await?;
                    let success = receipt.inner.inner.status();

                    match success {
                        true => {
                            println!(
                                "NFT Position {} burned successfully on attempt {}. TX: {}",
                                token_id, attempt, receipt.inner.transaction_hash
                            );
                            return Ok(true);
                        }
                        false => {
                            println!(
                                "Attempt {}: Failed to burn NFT Position {}. TX: {}",
                                attempt, token_id, receipt.inner.transaction_hash
                            );

                            if attempt < MAX_RETRIES {
                                println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                                tokio::time::sleep(tokio::time::Duration::from_secs(
                                    RETRY_DELAY_SECONDS,
                                ))
                                .await;
                            }
                        }
                    }
                }
                Err(e) => {
                    println!(
                        "Attempt {}: Burn transaction failed with error: {}",
                        attempt, e
                    );

                    if attempt < MAX_RETRIES {
                        println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                        tokio::time::sleep(tokio::time::Duration::from_secs(RETRY_DELAY_SECONDS))
                            .await;
                    } else {
                        return Err(e.into());
                    }
                }
            }
        }

        Err(eyre!("Failed to burn NFT after {} attempts", MAX_RETRIES))
    }
}
