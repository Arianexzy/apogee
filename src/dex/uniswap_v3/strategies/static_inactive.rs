use crate::chains::traits::Chain;
use crate::dex::uniswap_v3::position_manager::PositionManager;
use crate::utils::{
    constants::*,
    helpers::*,
    tick_math::{price_to_tick, tick_to_price},
};
use alloy::{
    primitives::{Address, U256},
    providers::Provider,
};
use chrono::{DateTime, Utc};
use eyre::Result;
use tokio::time::{Duration, Instant};

/// Executes a "Limit Order" style inactive strategy.
///
/// Designed for out-of-range positions (e.g., a buy order placed below current price).
/// The strategy remains dormant until the price crosses into the position's range, hence the name.
///
/// # Logic Flow
/// 1. **Idle Phase:** Polls the current tick. No action is taken until the price crosses
///    the `profit_taker_tick` (which acts as the activation trigger).
/// 2. **Active Phase:** Once activated, the strategy acts like a standard position manager:
///    - Enforces Stop Loss logic.
///    - Enforces a minimum duration hold (to avoid immediate chop-out).
///    - Checks for Take Profit conditions after the minimum duration.
///
/// # Arguments
/// * `stop_loss_price` - The price at which to bail if the trade goes wrong after activation.
/// * `profit_taker_price` - The activation price (limit price) for the order.
///
/// # Notes
/// The goal of this strategy is focus on minimizing Impermanent Loss by not immediately taking it
/// on, but rather wait for a drawdown to increase odds of a bounce back so the position will stop
/// out back at the top of the range.
pub struct StaticInactiveStrategy;

impl StaticInactiveStrategy {
    pub async fn execute<C, P>(
        pm: &PositionManager<C, P>,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
    {
        let pool_contract = pm.get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        let (token0, token1, tick_lower, tick_upper, _liquidity) =
            pm.get_position(token_id).await?;
        let decimals0 = pm.get_decimals(token0).await?;
        let decimals1 = pm.get_decimals(token1).await?;

        let is_shitcoin_token0 = !pm.chain.stable_coins().contains(&token0);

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
                    pm.close_position(token_id).await?;
                    break;
                }

                if entry_time.elapsed() >= min_duration_hrs {
                    if should_trigger_rebalance(is_shitcoin_token0, current_tick, profit_taker_tick)
                    {
                        println!("Profit taker triggered. Closing position...");
                        pm.close_position(token_id).await?;
                        break;
                    }
                }
            }

            // Sleep for X minutes
            tokio::time::sleep(tokio::time::Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }
}
