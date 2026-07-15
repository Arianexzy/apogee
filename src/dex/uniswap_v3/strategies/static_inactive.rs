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
    Idle,
    Active { profit_taking_enabled: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Wait,
    Activate,
    EnableProfitTaker,
    Close { reason: &'static str },
}

#[derive(Debug, Clone, Copy)]
struct StrategyContext {
    volatile_is_token0: bool,
    stop_loss_tick: I24,
    profit_taker_tick: I24,
    enable_profit_tick: I24,
}

pub struct StaticInactiveStrategy;

impl StaticInactiveStrategy {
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
            .ok_or_else(|| eyre!("inactive strategy requires one volatile asset"))?;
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

        let mut state = StrategyState::Idle;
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
                    match evaluate_decision(state, current_tick, &context) {
                        Decision::Wait => {}
                        Decision::Activate => state = StrategyState::Active { profit_taking_enabled: false },
                        Decision::EnableProfitTaker => {
                            state = StrategyState::Active { profit_taking_enabled: true };
                            tracing::info!(%token_id, "profit taker enabled");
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
    state: StrategyState,
    current_tick: I24,
    context: &StrategyContext,
) -> Decision {
    match state {
        StrategyState::Idle => {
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
