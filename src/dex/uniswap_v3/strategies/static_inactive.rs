use crate::chains::traits::Chain;
use crate::dex::uniswap_v3::position_manager::PositionManager;
use crate::rpc_retry;
use crate::utils::{
    constants::*,
    helpers::*,
    tick_math::{price_to_tick, tick_to_price},
};
use alloy::{
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use chrono::{DateTime, Utc};
use eyre::Result;
use tokio::time::{Duration, Instant, sleep};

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

enum StrategyState {
    /// Waiting for price to cross range
    Idle,
    /// Position is activated. Holds activation time
    Active { start_time: Instant },
}

enum Decision {
    /// Do nothing, sleep and loop again
    Wait,
    /// Switch from Idle to Active
    ActivatePosition,
    /// Exit strategy
    CloseAndExit { reason: &'static str },
}

struct StrategyContext {
    is_shitcoin: bool,
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    min_duration: Duration,
}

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
        // --- Setup Data ---
        let pool_contract = pm.get_pool_contract(pool_address).await?;
        let tick_spacing = rpc_retry!(pool_contract.tickSpacing().call())?;

        let (token0, token1, tick_lower, tick_upper, _liquidity) =
            pm.get_position(token_id).await?;
        let decimals0 = pm.get_decimals(token0).await?;
        let decimals1 = pm.get_decimals(token1).await?;

        let is_shitcoin_token0 = !pm.chain.stable_coins().contains(&token0);

        // --- Calculate Ticks ---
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

        // --- Logging ---
        let entry_time_display: DateTime<Utc> = Utc::now();
        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        let profit_taker_price = tick_to_price(profit_taker_tick, decimals0, decimals1)?;

        println!(
            "Position setup:\n Token ID: {} \n Profit Taker: {}\n  Stop Loss: {}\n  Entry Time: {}\n  --- Starting rebalancer loop...",
            token_id,
            profit_taker_price,
            stop_loss_price,
            entry_time_display.format("%Y-%m-%d %H:%M:%S"),
        );

        // --- Initialize State and Context ---
        let mut state = StrategyState::Idle;

        let context = StrategyContext {
            is_shitcoin: is_shitcoin_token0,
            stop_loss_tick,
            profit_taker_tick,
            min_duration: Duration::from_secs(MIN_DURATION_SECS),
        };

        loop {
            let slot0 = rpc_retry!(pool_contract.slot0().call())?;
            let current_tick = slot0.tick;

            let decision = Self::evaluate_decision(&state, current_tick, &context);

            match decision {
                Decision::Wait => {
                    // Do nothing, continue to sleep
                }
                Decision::ActivatePosition => {
                    println!("Price crossed threshold. Rebalancer ACTIVATED.");
                    // State transition to Active
                    state = StrategyState::Active {
                        start_time: Instant::now(),
                    }
                }
                Decision::CloseAndExit { reason } => {
                    println!("🚨{} triggered. Closing position...", reason);
                    pm.close_position(token_id).await?;
                    break;
                }
            }

            sleep(Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }

    /// Determines the next action based on state and market data
    fn evaluate_decision(
        state: &StrategyState,
        current_tick: I24,
        ctx: &StrategyContext,
    ) -> Decision {
        match state {
            // If idle, decide to activate
            StrategyState::Idle => {
                let is_price_below = if ctx.is_shitcoin {
                    current_tick <= ctx.profit_taker_tick
                } else {
                    current_tick >= ctx.profit_taker_tick
                };

                if is_price_below {
                    Decision::ActivatePosition
                } else {
                    Decision::Wait
                }
            }

            // If active, check stop loss and profit taker
            StrategyState::Active { start_time } => {
                // Check stop loss
                if should_trigger_stop_loss(ctx.is_shitcoin, current_tick, ctx.stop_loss_tick) {
                    return Decision::CloseAndExit {
                        reason: "Stop Loss",
                    };
                }

                // Check minimum duration
                if start_time.elapsed() < ctx.min_duration {
                    return Decision::Wait;
                }

                // Check profit taker (only after duration)
                if should_trigger_rebalance(ctx.is_shitcoin, current_tick, ctx.profit_taker_tick) {
                    return Decision::CloseAndExit {
                        reason: "Profit Taker",
                    };
                }

                Decision::Wait
            }
        }
    }
}
