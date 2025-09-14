use crate::config::app::AppConfig;
use crate::config::chains::base::BaseNetwork;
use crate::contracts::{IERC20, INonfungiblePositionManager::MintParams, IUniswapV3Pool};
use crate::dex::base::addresses::STABLE_COINS;
use crate::dex::base::position_manager::PositionManager;
use crate::utils::helpers::deadline;
use alloy::primitives::aliases::I24;
use alloy::primitives::{Address, U256};
use alloy::providers::Provider;
use eyre::Result;
use op_alloy_network::Optimism;
use std::sync::Arc;

pub struct UniV3Controller<P> {
    network: BaseNetwork,
    pub app: AppConfig,
    position_manager: Option<PositionManager<P>>,
}

impl UniV3Controller<()> {
    pub fn new() -> Result<Self> {
        Ok(Self {
            network: BaseNetwork::from_env(),
            app: AppConfig::new()?,
            position_manager: None,
        })
    }

    #[must_use]
    pub async fn with_write_provider(self) -> Result<UniV3Controller<impl Provider<Optimism>>> {
        let provider = self.network.write_provider().await?;
        let arc_provider = Arc::new(provider);
        let position_manager = PositionManager::new(Arc::clone(&arc_provider), self.app.clone());

        Ok(UniV3Controller {
            network: self.network,
            app: self.app,
            position_manager: Some(position_manager),
        })
    }
}

impl<P: Provider<Optimism>> UniV3Controller<P> {
    fn pm(&self) -> &PositionManager<P> {
        self.position_manager
            .as_ref()
            .expect("Position manager not initialized")
    }

    pub async fn get_pool_contract(
        &self,
        pool_address: Address,
    ) -> Result<IUniswapV3Pool::IUniswapV3PoolInstance<impl Provider<Optimism>, Optimism>> {
        let http_provider = self.network.http_provider().await?;
        Ok(IUniswapV3Pool::new(pool_address, http_provider))
    }

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;

        let slot0 = pool_contract.slot0().call().await?;
        let fee = pool_contract.fee().call().await?;
        let liquidity = pool_contract.liquidity().call().await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        println!("Current tick: {}", slot0.tick);
        println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
        println!("Current Fee Tier: {}", fee);
        println!("Current Liquidity: {}", liquidity);
        println!("Current Tick Spacing: {}", tick_spacing);

        Ok(())
    }

    pub async fn open_position(&self, params: MintParams) -> Result<()> {
        self.pm().open_position(params).await?;
        Ok(())
    }
    pub async fn close_position(&self, token_id: U256) -> Result<()> {
        self.pm().close_position(token_id).await?;
        Ok(())
    }

    pub async fn swap_token(&self, from_token: Address) -> Result<()> {
        self.pm().execute_swap(from_token).await?;
        Ok(())
    }

    pub async fn burn_nft(&self, token_id: U256) -> Result<()> {
        self.pm().burn_nft(token_id).await?;
        Ok(())
    }

    pub async fn rebalancer(&self, pool_address: Address, token_id: U256) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let positions = self.pm().nfpm.positions(token_id).call().await?;
        let mut liquidity = positions.liquidity;

        let (token0, token1, mut tick_lower, mut tick_upper) =
            self.pm().get_position(token_id).await?;

        let mut mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let mut tick_mid = mid - (mid % tick_spacing);

        let mut width = tick_upper - tick_lower;
        let mut tick_width = width - (width % tick_spacing);

        let is_shitcoin_token0 = !STABLE_COINS.contains(&token0);

        let mut stop_loss =
            self.pm()
                .determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper);
        println!("Position setup - Stop loss at tick: {}", stop_loss);

        let mut rebalance_tick =
            self.pm()
                .determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let mut rebalanced = false;

        loop {
            // Update all the variables if a rebalance occurred
            if rebalanced {
                (_, _, tick_lower, tick_upper) = self.pm().get_position(token_id).await?;

                // Snap the mid tick within a valid tick spacing. Otherwise, its an invalid tick
                mid = (tick_lower + tick_upper) / I24::try_from(2)?;
                tick_mid = mid - (mid % tick_spacing);

                width = tick_upper - tick_lower;
                tick_width = width - (width % tick_spacing);

                let positions = self.pm().nfpm.positions(token_id).call().await?;
                liquidity = positions.liquidity;

                rebalanced = false;
            }

            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;
            println!("Current Tick: {}", current_tick);

            if self
                .pm()
                .should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss)
            {
                println!("Stop loss triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            if self
                .pm()
                .should_trigger_rebalance(is_shitcoin_token0, current_tick, rebalance_tick)
            {
                rebalanced = true;
                println!("Rebalance triggered. Updating position...");

                // TODO: Consider batching the decrease_liquidity, collect and mint calls.

                self.pm()
                    .decrease_liquidity(token_id, liquidity, U256::ZERO, U256::ZERO)
                    .await?;
                let collect_results = self.pm().collect(token_id).await?;

                if is_shitcoin_token0 {
                    tick_lower = tick_mid;
                    tick_upper = tick_lower + tick_width;

                    // TODO: If shitcoin is token0, then amount1 should be all I need. But the problem is I think its already in wei or if it is USDC, the decimals will be different. Since shitcoin is token0, all the amount we need will be in amount1. Amount0 should be zero or close to it since at this point of the rebalancing we should be in all of token1. So if I knew for sure the returned amount1 amount was in wei and had 18 decimals like an erc20, I would have just tried to divide the amount1 by 2 and use that as the desired amounts for amount0_desired and amount1_desired...but I'm not sure.

                    let amount_desired = collect_results.token1_collected / U256::from(2);

                    let wallet = self.app.wallet_address;
                    let deadline = deadline();

                    // Build the mint params
                    // let mintParams = MintParams {};

                    // self.pm().open_position(mintParams);
                } else {
                    // TODO: Replace this with rebalancing with open_position logic
                    self.pm().update_trailing_stop_loss(
                        is_shitcoin_token0,
                        current_tick,
                        &mut stop_loss,
                        tick_lower,
                        tick_upper,
                        tick_mid,
                    );
                }
            }

            println!("Sleeping for 5 minutes...");
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;
        }

        Ok(())
    }

    pub async fn get_decimals(&self, token: Address) -> Result<u8> {
        let token_contract = IERC20::new(token, &self.pm().provider);
        Ok(token_contract.decimals().call().await?)
    }
}
