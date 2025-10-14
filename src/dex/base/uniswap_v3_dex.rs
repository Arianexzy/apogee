use crate::config::{app::AppConfig, chains::base::BaseNetwork};
use crate::contracts::INonfungiblePositionManager::MintParams;
use crate::dex::base::position_manager::RebalanceConfig;
use crate::dex::base::{
    addresses::STABLE_COINS,
    position_manager::{OpenPositionParams, PositionManager},
    utils::*,
};
use crate::utils::helpers::deadline;
use crate::utils::tick_math::tick_to_price;
use alloy::{
    primitives::aliases::I24,
    primitives::{Address, U256},
    providers::Provider,
};
use eyre::Result;
use op_alloy_network::Optimism;
use std::sync::Arc;

pub struct UniV3Controller<P> {
    network: BaseNetwork,
    pub app: AppConfig, // TODO: Consider deleting this. Not sure I need that here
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

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        self.pm().check_pool_data(pool_address).await?;
        Ok(())
    }

    pub async fn open_position(&self, params: OpenPositionParams) -> Result<()> {
        self.pm().open_position(params).await?;
        Ok(())
    }

    pub async fn close_position(&self, token_id: U256) -> Result<()> {
        self.pm().close_position(token_id).await?;
        Ok(())
    }

    pub async fn swap_token_for_usdc(&self, from_token: Address) -> Result<()> {
        self.pm().swap_all_to_usdc_from(from_token).await?;
        Ok(())
    }

    pub async fn swap_tokens(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
    ) -> Result<()> {
        self.pm().swap(from_token, to_token, amount).await?;
        Ok(())
    }

    pub async fn burn_nft(&self, token_id: U256) -> Result<()> {
        self.pm().burn_nft(token_id).await?;
        Ok(())
    }

    pub async fn update_profit_taker_tick(
        &self,
        pool_address: Address,
        token_id: U256,
        price: f64,
    ) -> Result<()> {
        self.pm()
            .update_profit_taker_tick(pool_address, token_id, price)
            .await?;
        Ok(())
    }

    pub async fn update_stop_loss_tick(
        &self,
        pool_address: Address,
        token_id: U256,
        price: f64,
    ) -> Result<()> {
        self.pm()
            .update_stop_loss_tick(pool_address, token_id, price)
            .await?;
        Ok(())
    }

    /// Simmple rebalancer that just closes the position when price is out of the tick range
    pub async fn rebalancer_v1(&self, pool_address: Address, token_id: U256) -> Result<()> {
        println!("Getting pool contract and position data...");
        let pool_contract = self.pm().get_pool_contract(pool_address).await?;

        let (token0, _token1, tick_lower, tick_upper, _liquidity) =
            self.pm().get_position(token_id).await?;

        let is_shitcoin_token0 = !STABLE_COINS.contains(&token0);

        let stop_loss_tick = determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper);
        let profit_taker_tick =
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let stop_loss_price = tick_to_price(stop_loss_tick)?;
        let profit_taker_price = tick_to_price(profit_taker_tick)?;

        let config = RebalanceConfig {
            profit_taker_tick: profit_taker_tick,
            stop_loss_tick: stop_loss_tick,
        };
        {
            let mut cfg = self.pm().rebalance_config.lock().await;
            *cfg = Some(config);
        }

        println!(
            "Position setup - Profit Taker: {}, Stop Loss: {} --- Starting rebalancer loop...",
            profit_taker_price, stop_loss_price
        );

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            let cfg_guard = self.pm().rebalance_config.lock().await;
            let (current_profit_tick, current_stop_tick) = if let Some(ref c) = *cfg_guard {
                (c.profit_taker_tick, c.stop_loss_tick)
            } else {
                // Fallback (unlikely though, but safe)
                (profit_taker_tick, stop_loss_tick)
            };
            drop(cfg_guard); // Unlock

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, current_stop_tick) {
                println!("Stop loss triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            if should_trigger_rebalance(is_shitcoin_token0, current_tick, current_profit_tick) {
                println!("Profit taker triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            // TODO: Probably add a timer to collect fees and sell them off every 8 hours or so

            // Sleep for X minutes
            tokio::time::sleep(tokio::time::Duration::from_secs(300)).await;

            // Clear config on exit
            {
                let mut cfg = self.pm().rebalance_config.lock().await;
                *cfg = None;
            }
        }

        Ok(())
    }

    pub async fn rebalancer_v2(&self, pool_address: Address, token_id: U256) -> Result<()> {
        println!("Getting pool contract and position data...");
        let pool_contract = self.pm().get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let (token0, token1, mut tick_lower, mut tick_upper, mut liquidity) =
            self.pm().get_position(token_id).await?;

        let mut tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let mut tick_mid_snapped = tick_mid - (tick_mid % tick_spacing);

        let mut tick_width = tick_upper - tick_lower;
        let mut tick_width_snapped = tick_width - (tick_width % tick_spacing);

        let is_shitcoin_token0 = !STABLE_COINS.contains(&token0);

        let mut stop_loss = determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper);

        // TODO: Convert the tick to price so i can see where the price stop loss is
        println!("Position setup - Stop loss at tick: {}", stop_loss);

        let mut rebalance_trigger_tick =
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let mut rebalanced = false;

        println!("Starting rebalancer loop...");
        loop {
            // Update all the variables if a rebalance occurred
            if rebalanced {
                (_, _, tick_lower, tick_upper, liquidity) =
                    self.pm().get_position(token_id).await?;

                // Snap the mid tick within a valid tick spacing. Otherwise, its an invalid tick
                tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
                tick_mid_snapped = tick_mid - (tick_mid % tick_spacing);

                tick_width = tick_upper - tick_lower;
                tick_width_snapped = tick_width - (tick_width % tick_spacing);

                rebalanced = false;
            }

            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss) {
                println!("Stop loss triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            if should_trigger_rebalance(is_shitcoin_token0, current_tick, rebalance_trigger_tick) {
                rebalanced = true;
                println!("Rebalance triggered. Updating position...");

                // TODO: Need to add error handling in case there is no liquidity to decrease. This will most likely happen on fly.io machine restarts but I need to add in logic to handle restarts anyways
                self.pm()
                    .decrease_liquidity(token_id, liquidity, U256::ZERO, U256::ZERO)
                    .await?;
                let collect_results = self.pm().collect(token_id).await?;

                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

                if is_shitcoin_token0 {
                    tick_lower = tick_mid_snapped;
                    // TODO: I need to verify that this will always result in a valid tick
                    tick_upper = tick_lower + tick_width_snapped;

                    let token1_amount = collect_results.token1_collected;

                    // Swap half back into shitcoin
                    let amount_to_swap = token1_amount / U256::from(2);
                    self.pm().swap(token1, token0, amount_to_swap).await?;

                    // I may need to wait for the swap to update on-chain but not sure
                    tokio::time::sleep(tokio::time::Duration::from_secs(10)).await;

                    let token0_balance = self.pm().get_token_balance(token0).await?;
                    let token1_balance = self.pm().get_token_balance(token1).await?;

                    let params = MintParams {
                        token0,
                        token1,
                        fee,
                        tickLower: tick_lower,
                        tickUpper: tick_upper,
                        amount0Desired: token0_balance,
                        amount1Desired: token1_balance,
                        amount0Min: U256::ZERO,
                        amount1Min: U256::ZERO,
                        recipient: self.app.wallet_address,
                        deadline: deadline(),
                    };

                    self.pm().rebalance_position(params).await?;
                    rebalance_trigger_tick = tick_upper;
                    stop_loss = tick_lower;
                } else {
                    // TODO: Replace this with rebalancing with open_position logic
                    update_trailing_stop_loss(
                        is_shitcoin_token0,
                        current_tick,
                        &mut stop_loss,
                        tick_lower,
                        tick_upper,
                        tick_mid,
                    );
                }
            }

            // Sleep for X minutes
            // TODO: Change this to be longer, maybe 5 mins, when going to production
            tokio::time::sleep(tokio::time::Duration::from_secs(120)).await;
        }

        Ok(())
    }
}
