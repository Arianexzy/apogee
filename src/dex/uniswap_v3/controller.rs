use crate::chains::traits::Chain;
use crate::config::{APP_CONFIG, app::AppConfig};
use crate::contracts::INonfungiblePositionManager::MintParams;
use crate::dex::uniswap_v3::position_manager::{OpenPositionParams, PositionManager};
use crate::utils::{
    constants::*,
    helpers::*,
    tick_math::{price_to_tick, snap_tick, tick_to_price},
};
use alloy::{
    network::AnyNetwork,
    primitives::aliases::I24,
    primitives::{Address, U256},
    providers::Provider,
    transports::http::reqwest::Url,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use eyre::Result;
use std::sync::Arc;
use tokio::time::{Duration, Instant};

pub struct UniV3Controller<C: Chain, P> {
    chain: C,
    pub app: AppConfig,
    position_manager: Option<PositionManager<C, P>>,
}

impl<C: Chain> UniV3Controller<C, ()> {
    pub fn new(chain: C) -> Result<Self> {
        Ok(Self {
            chain,
            app: APP_CONFIG.clone(),
            position_manager: None,
        })
    }

    pub async fn with_write_provider(
        self,
        http_rpc_url: Url,
    ) -> Result<UniV3Controller<C, impl Provider<AnyNetwork>>> {
        let provider = write_provider(http_rpc_url).await?;
        let arc_provider = Arc::new(provider);

        let pm = PositionManager::new(
            self.chain.clone(),
            Arc::clone(&arc_provider),
            self.app.clone(),
        );

        Ok(UniV3Controller {
            chain: self.chain,
            app: APP_CONFIG.clone(),
            position_manager: Some(pm),
        })
    }
}

impl<C, P> UniV3Controller<C, P>
where
    C: Chain,
    P: Provider<AnyNetwork>,
{
    fn pm(&self) -> &PositionManager<C, P> {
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

    pub async fn calculate_fees(&self, token_id: U256) -> Result<()> {
        self.pm().calculate_fees(token_id).await?;
        Ok(())
    }

    /// This rebalancer is immediately active and within range of the current price
    pub async fn static_active_rebalancer(
        &self,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
        max_duration_mins: u64,
    ) -> Result<()> {
        let pool_contract = self.pm().get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        let (token0, token1, tick_lower, tick_upper, _liquidity) =
            self.pm().get_position(token_id).await?;
        let decimals0 = self.pm().get_decimals(token0).await?;
        let decimals1 = self.pm().get_decimals(token1).await?;

        let is_shitcoin_token0 = !self.pm().chain.stable_coins().contains(&token0);

        let mut stop_loss_tick = if let Some(price) = stop_loss_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let mut profit_taker_tick = if let Some(price) = profit_taker_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let entry_time = Instant::now();
        let entry_time_display: DateTime<Utc> = Utc::now();
        let max_duration_hrs = Duration::from_secs(max_duration_mins * 60);
        let move_stops_duration_hrs = max_duration_hrs / 2;
        let move_stops_time_display = entry_time_display
            + ChronoDuration::from_std(move_stops_duration_hrs)
                .unwrap_or_else(|_| ChronoDuration::seconds(0));

        let tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        let profit_taker_price = tick_to_price(profit_taker_tick, decimals0, decimals1)?;
        let mid_tick_price = tick_to_price(tick_mid_snapped, decimals0, decimals1)?;

        let mut stops_already_adjusted = false;

        println!(
            "Position setup:\n  Profit Taker: {}\n  Stop Loss: {}\n  Mid Tick Price: {}\n  Entry Time: {}\n  Move Stop Time: {}\n  Max Duration: {} hours\n--- Starting rebalancer loop...",
            profit_taker_price,
            stop_loss_price,
            mid_tick_price,
            entry_time_display.format("%Y-%m-%d %H:%M:%S"),
            move_stops_time_display.format("%Y-%m-%d %H:%M:%S"),
            max_duration_hrs.as_secs() / 3600,
        );

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            if entry_time.elapsed() >= move_stops_duration_hrs && !stops_already_adjusted {
                let is_price_above = if is_shitcoin_token0 {
                    current_tick >= tick_mid_snapped
                } else {
                    current_tick <= tick_mid_snapped
                };

                if is_price_above {
                    // Tighten stop loss up/down toward mid tick
                    stop_loss_tick = tick_mid_snapped;
                    let new_stop_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
                    println!(
                        "Stop loss updated to mid tick.\nNew Stop Price: {}",
                        new_stop_price
                    );
                } else {
                    // Tighten profit taker up/down toward mid tick
                    profit_taker_tick = tick_mid_snapped;
                    let new_profit_taker_price =
                        tick_to_price(profit_taker_tick, decimals0, decimals1)?;
                    println!(
                        "Profit target updated to mid tick.\nNew Profit Target Price: {}",
                        new_profit_taker_price
                    );
                }
                stops_already_adjusted = true;
            }

            if entry_time.elapsed() >= max_duration_hrs {
                println!("Max duration exceeded. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss_tick) {
                println!("Stop loss triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            if should_trigger_rebalance(is_shitcoin_token0, current_tick, profit_taker_tick) {
                println!("Profit taker triggered. Closing position...");
                self.pm().close_position(token_id).await?;
                break;
            }

            // TODO: Probably add a timer to collect fees and sell them off every 8 hours or so

            // Sleep for X minutes
            tokio::time::sleep(tokio::time::Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }

    /// This rebalancer is set below the current price and only is active is price falls
    pub async fn static_inactive_rebalancer(
        &self,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
    ) -> Result<()> {
        let pool_contract = self.pm().get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        let (token0, token1, tick_lower, tick_upper, _liquidity) =
            self.pm().get_position(token_id).await?;
        let decimals0 = self.pm().get_decimals(token0).await?;
        let decimals1 = self.pm().get_decimals(token1).await?;

        let is_shitcoin_token0 = !self.pm().chain.stable_coins().contains(&token0);

        let stop_loss_tick = if let Some(price) = stop_loss_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let profit_taker_tick = if let Some(price) = profit_taker_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let entry_time_display: DateTime<Utc> = Utc::now();

        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        let profit_taker_price = tick_to_price(profit_taker_tick, decimals0, decimals1)?;

        println!(
            "Position setup:\n  Profit Taker: {}\n  Stop Loss: {}\n  Entry Time: {}\n  --- Starting rebalancer loop...",
            profit_taker_price,
            stop_loss_price,
            entry_time_display.format("%Y-%m-%d %H:%M:%S"),
        );

        let mut rebalancer_activated = false;
        let mut entry_time = Instant::now();
        let min_duration_hrs = Duration::from_secs(MIN_DURATION_SECS); // 1 hr

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            let is_price_below = if is_shitcoin_token0 {
                current_tick <= profit_taker_tick
            } else {
                current_tick >= profit_taker_tick
            };

            if is_price_below && !rebalancer_activated {
                println!("Rebalancer has been activated.");
                rebalancer_activated = true;
                entry_time = Instant::now();
            }

            // TODO: Refactor this. I would like to get rid of the nested if statements in favor of something more Rust idiomatic like match statements.

            if rebalancer_activated {
                if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss_tick) {
                    println!("Stop loss triggered. Closing position...");
                    self.pm().close_position(token_id).await?;
                    break;
                }

                if entry_time.elapsed() >= min_duration_hrs {
                    if should_trigger_rebalance(is_shitcoin_token0, current_tick, profit_taker_tick)
                    {
                        println!("Profit taker triggered. Closing position...");
                        self.pm().close_position(token_id).await?;
                        break;
                    }
                }
            }

            // Sleep for X minutes
            tokio::time::sleep(tokio::time::Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }

    pub async fn dynamic_rebalancer(&self, pool_address: Address, token_id: U256) -> Result<()> {
        println!("Getting pool contract and position data...");
        let pool_contract = self.pm().get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let (token0, token1, mut tick_lower, mut tick_upper, mut liquidity) =
            self.pm().get_position(token_id).await?;

        let decimals0 = self.pm().get_decimals(token0).await?;
        let decimals1 = self.pm().get_decimals(token1).await?;

        let mut tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let mut tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

        let mut tick_width = tick_upper - tick_lower;
        let mut tick_width_snapped = snap_tick(tick_width, tick_spacing)?;

        let is_shitcoin_token0 = !self.pm().chain.stable_coins().contains(&token0);

        let mut stop_loss_tick =
            determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        println!("Position setup - Stop loss: {}", stop_loss_price);

        let mut rebalance_trigger_tick =
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let mut rebalanced = false;

        loop {
            // Update all the variables if a rebalance occurred
            if rebalanced {
                (_, _, tick_lower, tick_upper, liquidity) =
                    self.pm().get_position(token_id).await?;

                tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
                tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

                tick_width = tick_upper - tick_lower;
                tick_width_snapped = snap_tick(tick_width, tick_spacing)?;

                rebalanced = false;
            }

            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss_tick) {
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

                tick_lower = tick_mid_snapped;
                // TODO: I need to verify that this will always result in a valid tick
                tick_upper = tick_lower + tick_width_snapped;

                let token0_amount = collect_results.token0_collected;
                let token1_amount = collect_results.token1_collected;

                // Swap half back into shitcoin
                if is_shitcoin_token0 {
                    let amount_to_swap = token1_amount / U256::from(2);
                    self.pm().swap(token1, token0, amount_to_swap).await?;
                } else {
                    let amount_to_swap = token0_amount / U256::from(2);
                    self.pm().swap(token0, token1, amount_to_swap).await?;
                }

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
                stop_loss_tick = tick_lower;

                let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
                println!("New Stop loss: {}", stop_loss_price);
            }

            // Sleep for X minutes
            // TODO: Change this to be longer, maybe 5 mins, when going to production
            tokio::time::sleep(tokio::time::Duration::from_secs(120)).await;
        }

        Ok(())
    }
}
