//! Time-limited exit policy for an existing, normally in-range Uniswap V3 position.
//!
//! Unlike the dynamic strategy, this strategy never mints a replacement range. It
//! watches fixed exit boundaries, tightens one boundary halfway through the allowed
//! lifetime, and fully closes the NFT when an exit condition wins.
//!
//! # Boundaries and token order
//!
//! The position must contain exactly one configured reference asset and one volatile
//! asset. Explicit prices are human-readable token1-per-token0 values and are snapped
//! to pool tick spacing. When a price is omitted, the position boundary is used:
//!
//! - Volatile token0: lower tick is stop loss; upper tick is profit taker.
//! - Volatile token1: upper tick is stop loss; lower tick is profit taker.
//!
//! This inversion is intentional because Uniswap always quotes token1 per token0.
//!
//! # Lifecycle and decision precedence
//!
//! 1. Validate the NFT/pool token pair and derive the initial boundaries.
//! 2. Start an in-process timer and poll every [`STRATEGY_POLL_INTERVAL`].
//! 3. For every sample, evaluate conditions in this order:
//!    - maximum duration;
//!    - stop loss;
//!    - profit taker;
//!    - one-time halfway tightening;
//!    - wait.
//! 4. At half duration, compare the current tick with the position midpoint:
//!    - on the favorable side, move the stop loss to the midpoint to protect gains;
//!    - on the adverse side, move the profit taker to the midpoint to seek an earlier exit.
//! 5. On any close decision, remove liquidity, collect proceeds, swap only the
//!    collected volatile amount to the settlement asset, and burn the empty NFT.
//!
//! Tightening changes only this process's in-memory thresholds; it does not place an
//! on-chain order. Restarting the process resets elapsed time and reconstructs the
//! original thresholds, so process supervision must account for that behavior.
//!
//! # Operational behavior
//!
//! `Ctrl-C` exits without closing the position. Read failures use bounded retries;
//! transaction submissions do not. Polling and confirmation latency can execute past
//! a configured price or duration. A close is also a multi-transaction, non-atomic
//! workflow, so a later failure may leave withdrawn assets in the wallet.

use std::time::Duration;

use alloy::{
    network::Network,
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use eyre::{Result, eyre};
use tokio::time::{Instant, MissedTickBehavior, interval};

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
        tick_math::{price_to_tick, snap_tick, tick_to_price},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifecycleStage {
    /// Initial thresholds are active and halfway tightening has not occurred.
    Initial,
    /// One boundary was moved to the midpoint; no further tightening is allowed.
    Tightened,
}

/// Mutable thresholds and lifecycle stage for the active runner.
#[derive(Debug, Clone, Copy)]
struct ActiveState {
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    stage: LifecycleStage,
}

/// Immutable direction and timing values derived during startup.
#[derive(Debug, Clone, Copy)]
struct StrategyContext {
    volatile_is_token0: bool,
    midpoint_tick: I24,
    max_duration: Duration,
    tighten_after: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    /// No threshold or time transition was reached.
    Wait,
    /// Update local boundaries once at half duration.
    TightenStops { stop_loss: I24, profit_taker: I24 },
    /// Fully unwind the managed position for the supplied reason.
    Close { reason: &'static str },
}

/// Runs the time-decaying static exit policy described in this module.
pub struct StaticActiveStrategy;

impl StaticActiveStrategy {
    /// Monitors one NFT until closure, interruption, or error.
    ///
    /// `stop_loss_price` and `profit_taker_price` override the corresponding range
    /// boundaries. `max_duration_minutes` must be non-zero and begins when this process
    /// starts, not when the NFT was minted.
    pub async fn execute<C, P>(
        manager: &PositionManager<C, P>,
        pool_address: Address,
        token_id: U256,
        stop_loss_price: Option<f64>,
        profit_taker_price: Option<f64>,
        max_duration_minutes: u64,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
        <C::Network as Network>::ReceiptResponse: DecodableReceipt,
    {
        // Convert the CLI duration once and reject values that would overflow or
        // cause an immediate close before any meaningful monitoring occurs.
        let max_duration = Duration::from_secs(
            max_duration_minutes
                .checked_mul(60)
                .ok_or_else(|| eyre!("max duration is too large"))?,
        );
        if max_duration.is_zero() {
            eyre::bail!("max duration must be greater than zero");
        }

        // Read the immutable pool/position setup and make sure this NFT actually
        // belongs to the token pair the caller asked the strategy to monitor.
        let pool = manager.pool(pool_address).await?;
        let position = manager.position(token_id).await?;
        if position.token0 != pool.token0 || position.token1 != pool.token1 {
            eyre::bail!("position tokens do not match the supplied pool");
        }

        // Token decimals convert optional human prices to ticks and make the
        // configured thresholds readable in logs.
        let (decimals0, decimals1) = tokio::try_join!(
            manager.decimals(position.token0),
            manager.decimals(position.token1),
        )?;

        // Asset direction determines which tick movement represents loss versus
        // profit. Reference/reference and unsupported pairs are rejected here.
        let pair = AssetPair::classify(
            manager.chain().metadata().reference_assets,
            position.token0,
            position.token1,
        )?;
        let volatile_is_token0 = pair
            .volatile_is_token0()
            .ok_or_else(|| eyre!("active strategy requires one volatile asset"))?;

        // Explicit prices override the NFT boundaries. Defaults treat the adverse
        // edge as stop loss and the favorable edge as profit taker.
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

        // The snapped midpoint is the single tightening target used at half time.
        // Snapping ensures any derived threshold remains valid for this pool.
        let midpoint_tick = snap_tick(
            (position.tick_lower + position.tick_upper) / I24::try_from(2)?,
            pool.tick_spacing,
        )?;

        // Context never changes. State contains only the two thresholds that can
        // change once when the halfway rule fires.
        let context = StrategyContext {
            volatile_is_token0,
            midpoint_tick,
            max_duration,
            tighten_after: max_duration / 2,
        };
        let mut state = ActiveState {
            stop_loss_tick,
            profit_taker_tick,
            stage: LifecycleStage::Initial,
        };
        log_setup(&state, &context, decimals0, decimals1)?;

        // Duration is measured from this process start, not from NFT mint time.
        // Delay prevents catch-up bursts after a slow RPC or close transaction.
        let started = Instant::now();
        let mut ticker = interval(STRATEGY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let pool_contract = manager.pool_contract(pool_address);

        loop {
            tokio::select! {
                // Operator interruption intentionally leaves the on-chain position
                // untouched. Restarting begins a fresh local duration and lifecycle.
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!(%token_id, "strategy stopped; position remains open");
                    return Ok(());
                }
                _ = ticker.tick() => {
                    // Only this idempotent market read is retried. Any close action
                    // below uses receipt-sequenced writes with no blind resubmission.
                    let current_tick = retry_read(|| async { pool_contract.slot0().call().await }).await?.tick;
                    match evaluate_decision(&state, current_tick, started.elapsed(), &context) {
                        Decision::Wait => {}
                        Decision::TightenStops { stop_loss, profit_taker } => {
                            // Tightening is local state only; it does not submit a
                            // transaction or place an on-chain conditional order.
                            state.stop_loss_tick = stop_loss;
                            state.profit_taker_tick = profit_taker;
                            state.stage = LifecycleStage::Tightened;
                            tracing::info!(
                                stop_loss = tick_to_price(stop_loss, decimals0, decimals1)?,
                                profit_taker = tick_to_price(profit_taker, decimals0, decimals1)?,
                                "strategy tightened exits"
                            );
                        }
                        Decision::Close { reason } => {
                            // Duration, stop loss, and profit taking share the same
                            // full unwind path and terminate the runner on success.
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
    state: &ActiveState,
    current_tick: I24,
    elapsed: Duration,
    context: &StrategyContext,
) -> Decision {
    // Exit checks precede tightening so an already-crossed boundary cannot be
    // weakened by the halfway transition.
    if elapsed >= context.max_duration {
        return Decision::Close {
            reason: "maximum duration",
        };
    }
    if should_trigger_stop_loss(
        context.volatile_is_token0,
        current_tick,
        state.stop_loss_tick,
    ) {
        return Decision::Close {
            reason: "stop loss",
        };
    }
    if should_trigger_rebalance(
        context.volatile_is_token0,
        current_tick,
        state.profit_taker_tick,
    ) {
        return Decision::Close {
            reason: "profit taker",
        };
    }
    if state.stage == LifecycleStage::Initial && elapsed >= context.tighten_after {
        // "Healthy" means favorable for the volatile asset. Tick direction flips
        // when that asset is token1 because the pool quote is token1 per token0.
        let price_is_healthy = if context.volatile_is_token0 {
            current_tick >= context.midpoint_tick
        } else {
            current_tick <= context.midpoint_tick
        };
        return if price_is_healthy {
            Decision::TightenStops {
                stop_loss: context.midpoint_tick,
                profit_taker: state.profit_taker_tick,
            }
        } else {
            Decision::TightenStops {
                stop_loss: state.stop_loss_tick,
                profit_taker: context.midpoint_tick,
            }
        };
    }
    Decision::Wait
}

fn log_setup(
    state: &ActiveState,
    context: &StrategyContext,
    decimals0: u8,
    decimals1: u8,
) -> Result<()> {
    tracing::info!(
        stop_loss = tick_to_price(state.stop_loss_tick, decimals0, decimals1)?,
        profit_taker = tick_to_price(state.profit_taker_tick, decimals0, decimals1)?,
        midpoint = tick_to_price(context.midpoint_tick, decimals0, decimals1)?,
        max_duration_minutes = context.max_duration.as_secs() / 60,
        "static active strategy started"
    );
    Ok(())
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
            midpoint_tick: tick(100),
            max_duration: Duration::from_secs(100),
            tighten_after: Duration::from_secs(50),
        }
    }

    fn state() -> ActiveState {
        ActiveState {
            stop_loss_tick: tick(0),
            profit_taker_tick: tick(200),
            stage: LifecycleStage::Initial,
        }
    }

    #[test]
    fn prioritizes_duration_and_price_exits() {
        assert_eq!(
            evaluate_decision(&state(), tick(100), Duration::from_secs(100), &context()),
            Decision::Close {
                reason: "maximum duration"
            }
        );
        assert_eq!(
            evaluate_decision(&state(), tick(0), Duration::ZERO, &context()),
            Decision::Close {
                reason: "stop loss"
            }
        );
        assert_eq!(
            evaluate_decision(&state(), tick(200), Duration::ZERO, &context()),
            Decision::Close {
                reason: "profit taker"
            }
        );
    }

    #[test]
    fn tightens_only_once_after_half_time() {
        assert_eq!(
            evaluate_decision(&state(), tick(150), Duration::from_secs(50), &context()),
            Decision::TightenStops {
                stop_loss: tick(100),
                profit_taker: tick(200)
            }
        );
    }
}
