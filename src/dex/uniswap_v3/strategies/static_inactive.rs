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
use eyre::Result;
use tokio::time::{Duration, sleep};

/// Executes a depth-dependent limit order strategy.
///
/// Designed for out-of-range positions placed below the current price (holding 100% stablecoin).
/// The strategy monitors price movements to enter a position during a drawdown and exits
/// only after specific depth conditions are met.
///
/// # Depth Mechanism
/// Unlike a standard limit order, this strategy enforces a **minimum price penetration** requirement.
/// The `profit_taker_price` acts as both the entry point and the exit target. However, the exit
/// logic is disabled until the price drops significantly into the range (defined as 25% of the
/// range width). This ensures the position accumulates sufficient tokens before attempting to sell
/// on a rebound.
///
/// # Logic Flow
/// 1. **Idle State:**
///    - The position remains active on-chain but logically idle in the script.
///    - The script polls the current tick until the price drops below `profit_taker_tick`.
///
/// 2. **Active State (Profit Taking Disabled):**
///    - The price has entered the range; the position is converting stablecoin to the target token.
///    - **Stop Loss:** Active. If the price drops below `stop_loss_tick`, the position closes immediately to limit losses.
///    - **Profit Taker:** Disabled. If the price rebounds above `profit_taker_tick` before reaching the depth threshold, the position remains open.
///
/// 3. **Active State (Profit Taking Enabled):**
///    - The price has dropped below the `enable_profit_tick` (calculated as 25% depth into the range).
///    - The internal state updates `profit_taking_enabled` to `true`.
///
/// 4. **Exit Execution:**
///    - **Rebound:** If the price rises back to `profit_taker_tick` AND `profit_taking_enabled` is true, the position closes (Profit).
///    - **Stop Loss:** If the price continues to fall below `stop_loss_tick`, the position closes (Loss Mitigation).
///
/// # Arguments
/// * `profit_taker_price` - The upper bound of the range. Acts as the entry trigger and the target exit price for a rebound.
/// * `stop_loss_price` - The lower bound of the range. Acts as the hard floor to close the position if the price collapses.
///
/// # Goal
/// To systematically enter a position during high volatility and capture fees/price appreciation on a mean-reverting bounce, while preventing premature exits on shallow price movements.

enum StrategyState {
    /// Waiting for price to cross range
    Idle,
    /// Position is activated. Holds activation time
    Active { profit_taking_enabled: bool },
}

enum Decision {
    /// Do nothing, sleep and loop again
    Wait,
    /// Switch from Idle to Active
    ActivatePosition,
    /// Price dipped low enough to justify closing on a rebound
    EnableProfitTaker,
    /// Exit strategy
    CloseAndExit { reason: &'static str },
}

struct StrategyContext {
    is_shitcoin: bool,
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    enable_profit_tick: I24,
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

        // --- Calculate Enable Profit Taker Tick ---
        let total_range = (profit_taker_tick - stop_loss_tick).abs();
        let penetration_depth = total_range / I24::try_from(4)?; // 25% depth

        let enable_profit_tick = if is_shitcoin_token0 {
            // Price drops (Tick drops). Target is LOWER than entry.
            profit_taker_tick - penetration_depth
        } else {
            // Price drops (Tick rises). Target is HIGHER than entry.
            profit_taker_tick + penetration_depth
        };

        // --- Logging ---
        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        let profit_taker_price = tick_to_price(profit_taker_tick, decimals0, decimals1)?;
        let enable_profit_price = tick_to_price(enable_profit_tick, decimals0, decimals1)?;

        println!(
            "Position setup:\n Token ID: {} \n Profit Taker: {}\n  Stop Loss: {}\n  Enable Profit Price: {}\n  --- Starting rebalancer loop...",
            token_id, profit_taker_price, stop_loss_price, enable_profit_price,
        );

        // --- Initialize State and Context ---
        let mut state = StrategyState::Idle;

        let context = StrategyContext {
            is_shitcoin: is_shitcoin_token0,
            stop_loss_tick,
            profit_taker_tick,
            enable_profit_tick,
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
                        profit_taking_enabled: false,
                    }
                }

                Decision::EnableProfitTaker => {
                    if let StrategyState::Active { .. } = state {
                        println!("🎯 Sufficient price drop (25% depth). Profit taking ENABLED.");
                        state = StrategyState::Active {
                            profit_taking_enabled: true,
                        };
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
            StrategyState::Active {
                profit_taking_enabled,
            } => {
                // Check stop loss (Always active)
                if should_trigger_stop_loss(ctx.is_shitcoin, current_tick, ctx.stop_loss_tick) {
                    return Decision::CloseAndExit {
                        reason: "Stop Loss",
                    };
                }

                // Check if price has dipped low enough to activate profit taking
                if !profit_taking_enabled {
                    let deep_enough = if ctx.is_shitcoin {
                        current_tick <= ctx.enable_profit_tick
                    } else {
                        current_tick >= ctx.enable_profit_tick
                    };

                    if deep_enough {
                        return Decision::EnableProfitTaker;
                    }
                }

                // Check profit taker (only if price has dipped low enough)
                if *profit_taking_enabled {
                    if should_trigger_rebalance(
                        ctx.is_shitcoin,
                        current_tick,
                        ctx.profit_taker_tick,
                    ) {
                        return Decision::CloseAndExit {
                            reason: "Profit Taker",
                        };
                    }
                }

                Decision::Wait
            }
        }
    }
}
