//! Perpetual range-following strategy for an existing Uniswap V3 position.
//!
//! This strategy is intended for a pair containing exactly one configured reference
//! asset and one volatile asset. It keeps the position's original tick width but
//! moves that range after favorable price expansion so liquidity can continue
//! earning fees near the market. An adverse boundary closes the position instead.
//!
//! # Trigger direction
//!
//! Uniswap ticks express token1 per token0, so the comparison direction depends on
//! which token is volatile:
//!
//! - Volatile token0: the lower tick is the stop loss and the upper tick rebalances.
//! - Volatile token1: the upper tick is the stop loss and the lower tick rebalances.
//!
//! The second case looks reversed when thinking in USD terms because token1-per-token0
//! is the inverse quote when token0 is the reference asset. The shared helper functions
//! encode this direction consistently for all strategies.
//!
//! # Lifecycle
//!
//! 1. Validate that the NFT's tokens and fee tier match the supplied pool.
//! 2. Poll the pool every [`STRATEGY_POLL_INTERVAL`].
//! 3. Close on the adverse range boundary. Closing removes liquidity, collects it,
//!    swaps the collected volatile amount to the chain settlement asset, and burns
//!    the empty NFT.
//! 4. Rebalance on the favorable range boundary:
//!    - remove all liquidity and collect the proceeds;
//!    - swap half of the collected reference amount into the volatile token;
//!    - measure the actual volatile balance increase from that confirmed swap;
//!    - mint a new NFT with the original tick width centered on the observed tick;
//!    - apply configured slippage minima and then try to burn the old empty NFT;
//!    - replace the in-memory state with the newly minted position.
//!
//! Only the amounts collected from the managed NFT and the measured swap output are
//! assigned to the new mint. Unrelated wallet balances are deliberately excluded.
//!
//! # Transaction and operational safety
//!
//! The rebalance is a sequence of confirmed transactions, not an atomic operation.
//! After liquidity is removed, a swap or mint can still fail and leave assets in the
//! wallet. The strategy returns the error instead of blindly retrying a write. If the
//! new NFT is successfully minted but burning the old empty NFT fails, monitoring
//! continues with the new NFT and logs the cleanup failure.
//!
//! `Ctrl-C` stops the runner without closing the active position. Restarting with the
//! current token ID reconstructs trigger state from chain data. Polling and transaction
//! latency mean execution can occur beyond the exact boundary price.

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
    learn::{OpenedRecord, record_open_after_success},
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
    /// Current price remains between the adverse and favorable boundaries.
    Wait,
    /// The adverse boundary was crossed; unwind to the settlement asset.
    StopLoss,
    /// The favorable boundary was crossed; move the range around current price.
    Rebalance,
}

/// On-chain position data plus the two directional boundary decisions derived from it.
#[derive(Debug, Clone, Copy)]
struct PositionState {
    position: PositionSnapshot,
    stop_loss_tick: I24,
    rebalance_tick: I24,
}

/// Runs the perpetual range-following policy described in this module.
pub struct DynamicStrategy;

impl DynamicStrategy {
    /// Monitors `initial_token_id` until it stops, errors, or reaches its stop loss.
    ///
    /// A favorable boundary can replace the original NFT with a newly minted token ID;
    /// subsequent iterations automatically monitor that new position. The caller must
    /// supply the pool that owns the NFT's token pair and fee tier.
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
        // Load both records up front so a mistyped pool cannot drive decisions for
        // an unrelated NFT. Dynamic rebalancing also reuses the pool fee tier.
        let pool = manager.pool(pool_address).await?;
        let initial = manager.position(initial_token_id).await?;
        if initial.token0 != pool.token0 || initial.token1 != pool.token1 {
            bail!("position tokens do not match the supplied pool");
        }
        if initial.fee != pool.fee {
            bail!("position fee tier does not match the supplied pool");
        }

        // Determine which token carries directional market risk. This controls
        // which range edge is adverse and which edge triggers a rebalance.
        let pair = AssetPair::classify(
            manager.chain().metadata().reference_assets,
            initial.token0,
            initial.token1,
        )?;
        let volatile_is_token0 = pair
            .volatile_is_token0()
            .ok_or_else(|| eyre!("dynamic strategy requires one volatile asset"))?;

        // Decimals are needed only to turn tick thresholds into readable prices
        // for logs; all strategy comparisons remain exact integer tick comparisons.
        let (decimals0, decimals1) = tokio::try_join!(
            manager.decimals(initial.token0),
            manager.decimals(initial.token1),
        )?;

        // The initial NFT defines both the range width and its adverse/favorable
        // boundaries. After every rebalance this state is rebuilt from the new NFT.
        let mut state = state_from_position(initial, volatile_is_token0);
        log_state(&state, decimals0, decimals1)?;

        // Delay missed ticks instead of running a burst of stale checks after a
        // slow RPC call or transaction sequence. Tokio's first tick fires immediately.
        let pool_contract = manager.pool_contract(pool_address);
        let mut ticker = interval(STRATEGY_POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                // Manual shutdown is deliberately non-destructive: the currently
                // tracked NFT remains open and can be resumed using its token ID.
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!(token_id = %state.position.token_id, "strategy stopped; position remains open");
                    return Ok(());
                }
                _ = ticker.tick() => {
                    // slot0 is an idempotent read, so bounded retry is safe here.
                    // Transaction submissions inside the chosen action are not retried.
                    let current_tick = retry_read(|| async { pool_contract.slot0().call().await }).await?.tick;
                    match evaluate_decision(&state, current_tick, volatile_is_token0) {
                        Decision::Wait => {}
                        Decision::StopLoss => {
                            // The adverse edge permanently exits this runner and
                            // liquidates collected volatile inventory to settlement.
                            tracing::warn!(token_id = %state.position.token_id, "dynamic strategy stop loss");
                            manager.close_position(state.position.token_id).await?;
                            return Ok(());
                        }
                        Decision::Rebalance => {
                            // The favorable edge replaces the NFT with a same-width
                            // range centered near current price, then monitors the new ID.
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
    // Stop loss wins if unusual configuration or a large gap satisfies both bounds.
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
    // Every write below waits for its own successful receipt. Do not retry this
    // sequence wholesale: an earlier step may already have changed wallet state.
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
    // The half-reference policy is intentionally simple and is not a quote-derived
    // optimal-liquidity calculation. Any unused amount remains in the wallet.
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

    // Preserve the strategy's risk/fee width while following the current market.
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

    // Learn: rebalance mints a new NFT outside open_position; record an open
    // so later close_position can pair on trade_id. Old open remains open
    // (synthetic close of the prior token_id is deferred).
    let opened = OpenedRecord::from_raw_mint(
        manager.chain().metadata().name,
        position.token0,
        position.token1,
        Some(position.fee.to::<u32>()),
        &minted,
        "strategy:dynamic",
    );
    let _ = record_open_after_success(opened);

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
