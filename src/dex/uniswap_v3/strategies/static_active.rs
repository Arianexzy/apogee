use crate::chains::traits::Chain;
use crate::dex::uniswap_v3::position_manager::PositionManager;
use crate::utils::{
    constants::*,
    helpers::*,
    tick_math::{price_to_tick, snap_tick, tick_to_price},
};
use alloy::{
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use eyre::Result;
use tokio::time::{Duration, Instant};

/// Executes a time-decaying active rebalancing strategy.
///
/// This strategy is designed for positions that are currently "in-range". It monitors
/// the pool's tick movements and enforces stop-loss/take-profit rules.
///
/// # lifecycle
/// 1. **Monitoring:** Enters a loop checking the pool slot0 state.
/// 2. **Stop Tightening:** At 50% of `max_duration_mins`, the stop-loss and profit-taker
///    ticks are moved closer to the current mid-tick to lock in outcomes.
/// 3. **Exit Conditions:** The loop breaks and closes the position if:
///    - The `stop_loss` or `profit_taker` ticks are crossed.
///    - The `max_duration_mins` is exceeded.
///
/// # Arguments
///
/// * `pm` - A reference to the initialized `PositionManager` for contract interactions.
/// * `pool_address` - The address of the Uniswap V3 Pool to monitor.
/// * `token_id` - The ID of the NFT position to manage.
/// * `stop_loss_price` - (Optional) Hard price floor in human-readable float (e.g. 1800.50). Calculated automatically if None.
/// * `profit_taker_price` - (Optional) Hard profit ceiling in human-readable float. Calculated automatically if None.
/// * `max_duration_mins` - The maximum lifespan of this position in minutes before forced closure.
///
/// # Errors
///
/// Returns an `Err` if:
/// - RPC calls fail (network issues).
/// - The position cannot be closed (gas issues or contract revert).
///
/// # Warning
/// This function contains an infinite loop and will block the current task until the position is closed.
pub struct StaticActiveStrategy;

impl StaticActiveStrategy {
    pub async fn execute<C, P>(
        pm: &PositionManager<C, P>,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
        max_duration_mins: u64,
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
                pm.close_position(token_id).await?;
                break;
            }

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss_tick) {
                println!("Stop loss triggered. Closing position...");
                pm.close_position(token_id).await?;
                break;
            }

            if should_trigger_rebalance(is_shitcoin_token0, current_tick, profit_taker_tick) {
                println!("Profit taker triggered. Closing position...");
                pm.close_position(token_id).await?;
                break;
            }

            // Sleep for X minutes
            tokio::time::sleep(tokio::time::Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }
}
