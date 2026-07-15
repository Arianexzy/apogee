//! Depth-gated rebound exit for an existing, normally out-of-range position.
//!
//! This strategy models a staged limit-order-like entry during a drawdown. The NFT
//! remains on-chain throughout; "idle" and "active" are local monitoring states, not
//! separate contract states. A shallow touch of the range is not enough to enable a
//! profitable rebound exit: price must first penetrate 25% of the configured tick
//! interval toward the stop loss.
//!
//! # Boundaries and quote direction
//!
//! The pair must contain one configured reference asset and one volatile asset.
//! Explicit prices are token1-per-token0 values snapped to pool tick spacing. Omitted
//! values use the position's adverse and favorable boundaries:
//!
//! - Volatile token0: stop loss is the lower tick and entry/rebound is the upper tick.
//! - Volatile token1: stop loss is the upper tick and entry/rebound is the lower tick.
//!
//! The 25% threshold is calculated in tick space, which is logarithmic; it is not a
//! 25% arithmetic price move.
//!
//! # State machine
//!
//! ```text
//! Idle
//!   -- adverse crossing of profit_taker_tick --> Active(disabled)
//! Active(disabled)
//!   -- reaches 25% penetration -------------> Active(enabled)
//! Active(disabled|enabled)
//!   -- reaches stop_loss_tick --------------> Close
//! Active(enabled)
//!   -- rebounds to profit_taker_tick --------> Close
//! ```
//!
//! While idle, the runner only looks for activation. Once active, the stop loss is
//! always enforced. Before the depth gate is enabled, a rebound to the entry boundary
//! deliberately does nothing; this prevents a shallow range touch from immediately
//! closing. After the gate is enabled, the same rebound boundary becomes the exit.
//!
//! Closing removes liquidity, collects proceeds, swaps only the collected volatile
//! amount into the chain settlement asset, and burns the empty NFT.
//!
//! # Operational behavior
//!
//! The state machine lives in memory. Restarting resets it to `Idle`, even if price had
//! previously enabled profit taking. `Ctrl-C` stops monitoring and leaves the NFT open.
//! Pool reads are retried, writes are never blindly resubmitted, and polling/receipt
//! latency can move execution beyond a boundary. Closing is non-atomic and can leave
//! withdrawn assets in the wallet if a later transaction fails.

use alloy::{
    network::Network,
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use eyre::{Result, eyre};
use tokio::time::{MissedTickBehavior, interval};

use crate::{
    chains::{Chain, receipt::DecodableReceipt},
    dex::uniswap_v3::position_manager::PositionManager,
    utils::rpc::retry_read,
    utils::{
        constants::STRATEGY_POLL_INTERVAL,
        helpers::{
            AssetPair, determine_rebalance_tick, determine_stop_loss_tick,
            should_trigger_rebalance, should_trigger_stop_loss,
        },
        tick_math::{price_to_tick, tick_to_price},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StrategyState {
    /// Waiting for price to enter the range in the adverse direction.
    Idle,
    /// Entry occurred; the rebound exit may still be gated by penetration depth.
    Active { profit_taking_enabled: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    /// No state transition or exit is required.
    Wait,
    /// Price entered the managed range; begin enforcing active-state rules.
    Activate,
    /// Sufficient depth was reached; a rebound may now close the position.
    EnableProfitTaker,
    /// Fully unwind the position for the supplied reason.
    Close { reason: &'static str },
}

/// Directional thresholds derived once when the strategy starts.
#[derive(Debug, Clone, Copy)]
struct StrategyContext {
    volatile_is_token0: bool,
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    enable_profit_tick: I24,
}

/// Runs the depth-gated rebound policy described in this module.
pub struct StaticInactiveStrategy;

impl StaticInactiveStrategy {
    /// Monitors one NFT until closure, interruption, or error.
    ///
    /// Optional stop-loss and profit-taker prices replace the corresponding position
    /// boundaries. This runner is intended for an inactive position but does not infer
    /// or reject its initial in-range status; the caller is responsible for choosing
    /// the appropriate static strategy.
    pub async fn execute<C, P>(
        manager: &PositionManager<C, P>,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
        <C::Network as Network>::ReceiptResponse: DecodableReceipt,
    {
        // Load both objects before entering the long-running loop. A token mismatch
        // usually means the wrong pool address was supplied and must fail safely.
        let pool = manager.pool(pool_address).await?;
        let position = manager.position(token_id).await?;
        if position.token0 != pool.token0 || position.token1 != pool.token1 {
            eyre::bail!("position tokens do not match the supplied pool");
        }

        // Decimals support human-price overrides and readable startup logging;
        // strategy decisions themselves stay in integer tick space.
        let (decimals0, decimals1) = tokio::try_join!(
            manager.decimals(position.token0),
            manager.decimals(position.token1),
        )?;

        // Identify the volatile side so entry, stop, and rebound comparisons work
        // correctly for either Uniswap token ordering.
        let pair = AssetPair::classify(
            manager.chain().metadata().reference_assets,
            position.token0,
            position.token1,
        )?;
        let volatile_is_token0 = pair
            .volatile_is_token0()
            .ok_or_else(|| eyre!("inactive strategy requires one volatile asset"))?;

        // Optional CLI prices replace the NFT edges. With defaults, the favorable
        // edge doubles as both the adverse entry crossing and later rebound exit.
        let stop_loss_tick = match stop_loss_price {
            Some(price) => price_to_tick(price, decimals0, decimals1, pool.tick_spacing)?,
            None => determine_stop_loss_tick(
                volatile_is_token0,
                position.tick_lower,
                position.tick_upper,
            ),
        };
        let profit_taker_tick = match profit_taker_price {
            Some(price) => price_to_tick(price, decimals0, decimals1, pool.tick_spacing)?,
            None => determine_rebalance_tick(
                volatile_is_token0,
                position.tick_lower,
                position.tick_upper,
            ),
        };

        // The depth gate is one quarter of the tick distance from entry to stop.
        // It is placed toward the stop, with direction determined by token ordering.
        let penetration = (profit_taker_tick - stop_loss_tick).abs() / I24::try_from(4)?;
        let enable_profit_tick = if volatile_is_token0 {
            profit_taker_tick - penetration
        } else {
            profit_taker_tick + penetration
        };
        let context = StrategyContext {
            volatile_is_token0,
            stop_loss_tick,
            profit_taker_tick,
            enable_profit_tick,
        };
        tracing::info!(
            %token_id,
            stop_loss = tick_to_price(stop_loss_tick, decimals0, decimals1)?,
            profit_taker = tick_to_price(profit_taker_tick, decimals0, decimals1)?,
            enable_profit = tick_to_price(enable_profit_tick, decimals0, decimals1)?,
            "static inactive strategy started"
        );

        // Every process starts idle. Activation and profit-gate state are not stored
        // on-chain, so restarting deliberately reconstructs this initial state.
        let mut state = StrategyState::Idle;

        // Delay missed ticks rather than rapidly replaying stale checks after a slow
        // RPC or transaction. Tokio performs the first market check immediately.
        let mut ticker = interval(STRATEGY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let pool_contract = manager.pool_contract(pool_address);
        loop {
            tokio::select! {
                // Manual shutdown never interprets interruption as an exit signal;
                // the NFT stays open for later manual handling or restart.
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!(%token_id, "strategy stopped; position remains open");
                    return Ok(());
                }
                _ = ticker.tick() => {
                    // Bounded retry is safe for slot0 because it cannot change chain
                    // state. The close workflow selected below is never blindly retried.
                    let current_tick = retry_read(|| async { pool_contract.slot0().call().await }).await?.tick;
                    match evaluate_decision(state, current_tick, &context) {
                        Decision::Wait => {}
                        // Crossing the entry boundary starts risk monitoring but does
                        // not yet allow a shallow rebound to close the position.
                        Decision::Activate => state = StrategyState::Active { profit_taking_enabled: false },
                        Decision::EnableProfitTaker => {
                            // Once sufficient depth is observed, the state remains
                            // enabled until close or process restart.
                            state = StrategyState::Active { profit_taking_enabled: true };
                            tracing::info!(%token_id, "profit taker enabled");
                        }
                        Decision::Close { reason } => {
                            // Stop loss or an enabled rebound fully unwinds the NFT
                            // through the shared receipt-sequenced close workflow.
                            tracing::warn!(reason, %token_id, "strategy closing position");
                            manager.close_position(token_id).await?;
                            return Ok(());
                        }
                    }
                }
            }
        }
    }
}

fn evaluate_decision(
    state: StrategyState,
    current_tick: I24,
    context: &StrategyContext,
) -> Decision {
    match state {
        StrategyState::Idle => {
            // Entry direction flips with token order because ticks always quote
            // token1 per token0.
            let crossed_entry = if context.volatile_is_token0 {
                current_tick <= context.profit_taker_tick
            } else {
                current_tick >= context.profit_taker_tick
            };
            if crossed_entry {
                Decision::Activate
            } else {
                Decision::Wait
            }
        }
        StrategyState::Active {
            profit_taking_enabled,
        } => {
            // Risk control is checked before enabling or taking profit.
            if should_trigger_stop_loss(
                context.volatile_is_token0,
                current_tick,
                context.stop_loss_tick,
            ) {
                return Decision::Close {
                    reason: "stop loss",
                };
            }
            let deep_enough = if context.volatile_is_token0 {
                current_tick <= context.enable_profit_tick
            } else {
                current_tick >= context.enable_profit_tick
            };
            if !profit_taking_enabled && deep_enough {
                return Decision::EnableProfitTaker;
            }
            if profit_taking_enabled
                && should_trigger_rebalance(
                    context.volatile_is_token0,
                    current_tick,
                    context.profit_taker_tick,
                )
            {
                return Decision::Close {
                    reason: "profit taker",
                };
            }
            Decision::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(value: i32) -> I24 {
        I24::try_from(value).expect("valid i24")
    }

    fn context() -> StrategyContext {
        StrategyContext {
            volatile_is_token0: true,
            stop_loss_tick: tick(0),
            profit_taker_tick: tick(100),
            enable_profit_tick: tick(75),
        }
    }

    #[test]
    fn follows_inactive_lifecycle() {
        assert_eq!(
            evaluate_decision(StrategyState::Idle, tick(101), &context()),
            Decision::Wait
        );
        assert_eq!(
            evaluate_decision(StrategyState::Idle, tick(100), &context()),
            Decision::Activate
        );
        assert_eq!(
            evaluate_decision(
                StrategyState::Active {
                    profit_taking_enabled: false
                },
                tick(75),
                &context(),
            ),
            Decision::EnableProfitTaker
        );
        assert_eq!(
            evaluate_decision(
                StrategyState::Active {
                    profit_taking_enabled: true
                },
                tick(100),
                &context(),
            ),
            Decision::Close {
                reason: "profit taker"
            }
        );
    }
}
