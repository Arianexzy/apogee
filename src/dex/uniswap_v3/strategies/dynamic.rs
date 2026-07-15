use alloy::{
    network::Network,
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use eyre::{Result, bail, eyre};
use tokio::time::{MissedTickBehavior, interval};

use crate::{
    chains::{Chain, receipt::DecodableReceipt},
    dex::uniswap_v3::{
        position_manager::PositionManager,
        types::{PositionSnapshot, RawMintParams},
    },
    utils::rpc::retry_read,
    utils::{
        constants::STRATEGY_POLL_INTERVAL,
        helpers::{
            AssetPair, determine_rebalance_tick, determine_stop_loss_tick,
            should_trigger_rebalance, should_trigger_stop_loss,
        },
        tick_math::{snap_tick, tick_to_price},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    Wait,
    StopLoss,
    Rebalance,
}

#[derive(Debug, Clone, Copy)]
struct PositionState {
    position: PositionSnapshot,
    stop_loss_tick: I24,
    rebalance_tick: I24,
}

pub struct DynamicStrategy;

impl DynamicStrategy {
    pub async fn execute<C, P>(
        manager: &PositionManager<C, P>,
        pool_address: Address,
        initial_token_id: U256,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
        <C::Network as Network>::ReceiptResponse: DecodableReceipt,
    {
        let pool = manager.pool(pool_address).await?;
        let initial = manager.position(initial_token_id).await?;
        if initial.token0 != pool.token0 || initial.token1 != pool.token1 {
            bail!("position tokens do not match the supplied pool");
        }
        if initial.fee != pool.fee {
            bail!("position fee tier does not match the supplied pool");
        }
        let pair = AssetPair::classify(
            manager.chain().metadata().reference_assets,
            initial.token0,
            initial.token1,
        )?;
        let volatile_is_token0 = pair
            .volatile_is_token0()
            .ok_or_else(|| eyre!("dynamic strategy requires one volatile asset"))?;
        let (decimals0, decimals1) = tokio::try_join!(
            manager.decimals(initial.token0),
            manager.decimals(initial.token1),
        )?;
        let mut state = state_from_position(initial, volatile_is_token0);
        log_state(&state, decimals0, decimals1)?;

        let pool_contract = manager.pool_contract(pool_address);
        let mut ticker = interval(STRATEGY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!(token_id = %state.position.token_id, "strategy stopped; position remains open");
                    return Ok(());
                }
                _ = ticker.tick() => {
                    let current_tick = retry_read(|| async { pool_contract.slot0().call().await }).await?.tick;
                    match evaluate_decision(&state, current_tick, volatile_is_token0) {
                        Decision::Wait => {}
                        Decision::StopLoss => {
                            tracing::warn!(token_id = %state.position.token_id, "dynamic strategy stop loss");
                            manager.close_position(state.position.token_id).await?;
                            return Ok(());
                        }
                        Decision::Rebalance => {
                            let new_token_id = perform_rebalance(
                                manager,
                                &state.position,
                                current_tick,
                                pool.tick_spacing,
                                volatile_is_token0,
                            ).await?;
                            state = state_from_position(
                                manager.position(new_token_id).await?,
                                volatile_is_token0,
                            );
                            log_state(&state, decimals0, decimals1)?;
                        }
                    }
                }
            }
        }
    }
}

fn evaluate_decision(
    state: &PositionState,
    current_tick: I24,
    volatile_is_token0: bool,
) -> Decision {
    if should_trigger_stop_loss(volatile_is_token0, current_tick, state.stop_loss_tick) {
        Decision::StopLoss
    } else if should_trigger_rebalance(volatile_is_token0, current_tick, state.rebalance_tick) {
        Decision::Rebalance
    } else {
        Decision::Wait
    }
}

async fn perform_rebalance<C, P>(
    manager: &PositionManager<C, P>,
    position: &PositionSnapshot,
    current_tick: I24,
    tick_spacing: I24,
    volatile_is_token0: bool,
) -> Result<U256>
where
    C: Chain,
    P: Provider<C::Network>,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    manager
        .decrease_liquidity(position.token_id, position.liquidity)
        .await?;
    let collected = manager.collect(position.token_id).await?;

    let (reference, volatile, reference_amount, volatile_amount) = if volatile_is_token0 {
        (
            position.token1,
            position.token0,
            collected.amount1,
            collected.amount0,
        )
    } else {
        (
            position.token0,
            position.token1,
            collected.amount0,
            collected.amount1,
        )
    };
    let swap_amount = reference_amount / U256::from(2);
    let acquired_volatile = if swap_amount == U256::ZERO {
        U256::ZERO
    } else {
        let before = manager.token_balance(volatile).await?;
        manager.swap_exact(reference, volatile, swap_amount).await?;
        let after = manager.token_balance(volatile).await?;
        after
            .checked_sub(before)
            .ok_or_else(|| eyre!("volatile balance decreased during rebalance swap"))?
    };

    let remaining_reference = reference_amount.saturating_sub(swap_amount);
    let total_volatile = volatile_amount.saturating_add(acquired_volatile);
    let (amount0_desired, amount1_desired) = if volatile_is_token0 {
        (total_volatile, remaining_reference)
    } else {
        (remaining_reference, total_volatile)
    };

    let width = position.tick_upper - position.tick_lower;
    let half_width = width / I24::try_from(2)?;
    let tick_lower = snap_tick(current_tick - half_width, tick_spacing)?;
    let tick_upper = snap_tick(current_tick + half_width, tick_spacing)?;
    if tick_lower >= tick_upper {
        bail!("rebalance range collapsed after snapping to tick spacing");
    }
    let minted = manager
        .mint(RawMintParams {
            token0: position.token0,
            token1: position.token1,
            fee: position.fee,
            tick_lower,
            tick_upper,
            amount0_desired,
            amount1_desired,
            amount0_min: manager.minimum_amount(amount0_desired),
            amount1_min: manager.minimum_amount(amount1_desired),
        })
        .await?;

    if let Err(error) = manager.burn(position.token_id).await {
        tracing::warn!(
            token_id = %position.token_id,
            %error,
            "new position is active, but old empty NFT could not be burned"
        );
    }
    Ok(minted.token_id)
}

fn state_from_position(position: PositionSnapshot, volatile_is_token0: bool) -> PositionState {
    PositionState {
        stop_loss_tick: determine_stop_loss_tick(
            volatile_is_token0,
            position.tick_lower,
            position.tick_upper,
        ),
        rebalance_tick: determine_rebalance_tick(
            volatile_is_token0,
            position.tick_lower,
            position.tick_upper,
        ),
        position,
    }
}

fn log_state(state: &PositionState, decimals0: u8, decimals1: u8) -> Result<()> {
    tracing::info!(
        token_id = %state.position.token_id,
        stop_loss = tick_to_price(state.stop_loss_tick, decimals0, decimals1)?,
        rebalance = tick_to_price(state.rebalance_tick, decimals0, decimals1)?,
        "dynamic strategy position active"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use alloy::primitives::{address, aliases::U24};

    use super::*;

    fn tick(value: i32) -> I24 {
        I24::try_from(value).expect("valid i24")
    }

    fn state() -> PositionState {
        PositionState {
            position: PositionSnapshot {
                token_id: U256::from(1),
                token0: address!("0000000000000000000000000000000000000001"),
                token1: address!("0000000000000000000000000000000000000002"),
                fee: U24::from(3_000),
                tick_lower: tick(0),
                tick_upper: tick(200),
                liquidity: 1,
            },
            stop_loss_tick: tick(0),
            rebalance_tick: tick(200),
        }
    }

    #[test]
    fn chooses_stop_rebalance_or_wait() {
        assert_eq!(
            evaluate_decision(&state(), tick(0), true),
            Decision::StopLoss
        );
        assert_eq!(
            evaluate_decision(&state(), tick(200), true),
            Decision::Rebalance
        );
        assert_eq!(evaluate_decision(&state(), tick(100), true), Decision::Wait);
    }
}
