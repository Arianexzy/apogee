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

#[derive(Debug, PartialEq)]
enum LifecycleStage {
    /// Initial face with wide stops, wait for half-time
    Initial,
    /// Stops have been tighted at mid-tick
    Tightened,
}

/// Holds the MUTABLE state of the strategy
struct ActiveState {
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    stage: LifecycleStage,
}

/// Holds the IMMUTABLE context
struct StrategyContext {
    is_shitcoin: bool,
    tick_mid_snapped: I24,
    max_duration: Duration,
    tighten_duration: Duration,
    start_time: Instant,
}

enum Decision {
    Wait,
    TightenStops { new_sl: I24, new_pt: I24 },
    ClosePosition { reason: &'static str },
}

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
        // --- Setup Data ---
        let pool_contract = pm.get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        let (token0, token1, tick_lower, tick_upper, _liquidity) =
            pm.get_position(token_id).await?;
        let decimals0 = pm.get_decimals(token0).await?;
        let decimals1 = pm.get_decimals(token1).await?;

        let is_shitcoin_token0 = !pm.chain.stable_coins().contains(&token0);

        // --- Calculate Ticks ---
        let initial_sl_tick = if let Some(price) = stop_loss_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let initial_pt_tick = if let Some(price) = profit_taker_price {
            price_to_tick(price, decimals0, decimals1, tick_spacing)?
        } else {
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper)
        };

        let tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

        // --- Context & State Initialization ---
        let max_duration = Duration::from_secs(max_duration_mins * 60);
        let tighten_duration = max_duration / 2;
        let start_time = Instant::now();

        let context = StrategyContext {
            is_shitcoin: is_shitcoin_token0,
            tick_mid_snapped,
            max_duration,
            tighten_duration,
            start_time,
        };

        let mut state = ActiveState {
            stop_loss_tick: initial_sl_tick,
            profit_taker_tick: initial_pt_tick,
            stage: LifecycleStage::Initial,
        };

        // --- Logging ---
        let entry_display: DateTime<Utc> = Utc::now();
        let move_time_display = entry_display
            + ChronoDuration::from_std(tighten_duration).unwrap_or(ChronoDuration::seconds(0));

        let sl_disp = tick_to_price(state.stop_loss_tick, decimals0, decimals1)?;
        let pt_disp = tick_to_price(state.profit_taker_tick, decimals0, decimals1)?;
        let mid_disp = tick_to_price(tick_mid_snapped, decimals0, decimals1)?;

        println!(
            "Position setup:\n  Profit Taker: {}\n  Stop Loss: {}\n  Mid Price: {}\n  Entry: {}\n  Tighten Time: {}\n  Max Duration: {} hrs",
            pt_disp,
            sl_disp,
            mid_disp,
            entry_display.format("%H:%M:%S"),
            move_time_display.format("%H:%M:%S"),
            max_duration_mins as f64 / 60.0
        );

        loop {
            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            let decision = Self::evaluate_decision(&state, current_tick, &context);

            match decision {
                Decision::Wait => {
                    // No state change, continue to sleep
                }

                Decision::TightenStops { new_sl, new_pt } => {
                    state.stop_loss_tick = new_sl;
                    state.profit_taker_tick = new_pt;
                    state.stage = LifecycleStage::Tightened;

                    // Convert ticks to price for display only
                    let new_sl_price = tick_to_price(new_sl, decimals0, decimals1)?;
                    let new_pt_price = tick_to_price(new_pt, decimals0, decimals1)?;

                    println!(
                        "⏱️ Time threshold reached. Tightening stops to Mid Tick.\n  New Stop Loss: {}\n  New Profit Taker: {}",
                        new_sl_price, new_pt_price
                    );
                }

                Decision::ClosePosition { reason } => {
                    println!("🚨 {} triggered. Closing position...", reason);
                    pm.close_position(token_id).await?;
                    break;
                }
            }

            tokio::time::sleep(Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }

    /// Takes State & Market data -> Returns Decision
    fn evaluate_decision(
        state: &ActiveState,
        current_tick: I24,
        ctx: &StrategyContext,
    ) -> Decision {
        let elapsed = ctx.start_time.elapsed();

        // Check max duration
        if elapsed >= ctx.max_duration {
            return Decision::ClosePosition {
                reason: "Max duration exceeded",
            };
        }

        // Check stop loss and profit taker
        if should_trigger_stop_loss(ctx.is_shitcoin, current_tick, state.stop_loss_tick) {
            return Decision::ClosePosition {
                reason: "Stop Loss",
            };
        }

        if should_trigger_rebalance(ctx.is_shitcoin, current_tick, state.profit_taker_tick) {
            return Decision::ClosePosition {
                reason: "Profit Taker",
            };
        }

        // Check to tighten stops - runs only if not already tightened and time condition met
        if state.stage == LifecycleStage::Initial && elapsed >= ctx.tighten_duration {
            // Determine which side the price is on relative to the middle
            let is_price_above_mid = if ctx.is_shitcoin {
                current_tick >= ctx.tick_mid_snapped
            } else {
                current_tick <= ctx.tick_mid_snapped
            };

            // Calculate new ticks
            let (new_sl, new_pt) = if is_price_above_mid {
                // Price is healthy/high -> Bring Stop Loss UP to the mid tick
                (ctx.tick_mid_snapped, state.profit_taker_tick)
            } else {
                // Price is weak/low -> Bring Profit Taker DOWN to the mid tick
                (state.stop_loss_tick, ctx.tick_mid_snapped)
            };

            return Decision::TightenStops { new_sl, new_pt };
        }

        Decision::Wait
    }
}
