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
    Initial,
    Tightened,
}

#[derive(Debug, Clone, Copy)]
struct ActiveState {
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    stage: LifecycleStage,
}

#[derive(Debug, Clone, Copy)]
struct StrategyContext {
    volatile_is_token0: bool,
    midpoint_tick: I24,
    max_duration: Duration,
    tighten_after: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Wait,
    TightenStops { stop_loss: I24, profit_taker: I24 },
    Close { reason: &'static str },
}

pub struct StaticActiveStrategy;

impl StaticActiveStrategy {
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
        let max_duration = Duration::from_secs(
            max_duration_minutes
                .checked_mul(60)
                .ok_or_else(|| eyre!("max duration is too large"))?,
        );
        if max_duration.is_zero() {
            eyre::bail!("max duration must be greater than zero");
        }

        let pool = manager.pool(pool_address).await?;
        let position = manager.position(token_id).await?;
        if position.token0 != pool.token0 || position.token1 != pool.token1 {
            eyre::bail!("position tokens do not match the supplied pool");
        }
        let (decimals0, decimals1) = tokio::try_join!(
            manager.decimals(position.token0),
            manager.decimals(position.token1),
        )?;
        let pair = AssetPair::classify(
            manager.chain().metadata().reference_assets,
            position.token0,
            position.token1,
        )?;
        let volatile_is_token0 = pair
            .volatile_is_token0()
            .ok_or_else(|| eyre!("active strategy requires one volatile asset"))?;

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
        let midpoint_tick = snap_tick(
            (position.tick_lower + position.tick_upper) / I24::try_from(2)?,
            pool.tick_spacing,
        )?;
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

        let started = Instant::now();
        let mut ticker = interval(STRATEGY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let pool_contract = manager.pool_contract(pool_address);

        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!(%token_id, "strategy stopped; position remains open");
                    return Ok(());
                }
                _ = ticker.tick() => {
                    let current_tick = retry_read(|| async { pool_contract.slot0().call().await }).await?.tick;
                    match evaluate_decision(&state, current_tick, started.elapsed(), &context) {
                        Decision::Wait => {}
                        Decision::TightenStops { stop_loss, profit_taker } => {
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
