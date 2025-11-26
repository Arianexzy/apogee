use crate::chains::traits::Chain;
use crate::config::app::AppConfig;
use crate::contracts::INonfungiblePositionManager::MintParams;
use crate::contracts::IUniswapV3Pool::IUniswapV3PoolInstance;
use crate::dex::uniswap_v3::position_manager::PositionManager;
use crate::utils::{
    constants::LOOP_INTERVAL_TIME,
    helpers::*,
    tick_math::{snap_tick, tick_to_price},
};
use alloy::primitives::aliases::U24;
use alloy::{
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use eyre::Result;
use std::sync::Arc;
use tokio::time::{Duration, sleep};

/// Executes a perpetual dynamic rebalancing strategy.
///
/// Unlike static strategies, this does not exit to stablecoin upon triggering.
/// Instead, it reconstructs the position around the new price center to maintain
/// fee generation efficiency.
///
/// # The Rebalance Cycle
/// When a price boundary is breached:
/// 1. **Liquidity Removal:** 100% of liquidity is withdrawn from the NFT.
/// 2. **Fee Collection:** Unclaimed fees are collected.
/// 3. **Ratio Adjustment:** Tokens are swapped on the open market to achieve the
///    50/50 (or range-specific) value ratio required for the new range.
/// 4. **Re-Minting:** Liquidity is added back into a new range centered on the current tick.
/// 5. **State Update:** New stop-loss and rebalance triggers are calculated.
///
/// # Arguments
/// * `token_id` - The initial token ID. **Note:** The Strategy might burn this ID
///   and mint a new one, but currently creates new positions on top.

/// Holds the mutable data that defines the current open position.
#[derive(Debug)]
struct PositionState {
    token_id: U256,
    tick_lower: I24,
    tick_upper: I24,
    liquidity: u128,
    // Triggers
    stop_loss_tick: I24,
    rebalance_trigger_tick: I24,
}

/// Holds configuration and static contract data (read-only).
struct StrategyContext<'a, C: Chain, P> {
    pm: &'a PositionManager<C, P>,
    app: &'a AppConfig,
    pool_contract: IUniswapV3PoolInstance<Arc<P>, C::Network>,
    token0: Address,
    token1: Address,
    decimals0: u8,
    decimals1: u8,
    fee: U24,
    tick_spacing: I24,
    is_shitcoin: bool,
}

enum Decision {
    Wait,
    TriggerStopLoss,
    TriggerRebalance,
}

pub struct DynamicStrategy;

impl DynamicStrategy {
    pub async fn execute<C, P>(
        pm: &PositionManager<C, P>,
        app: AppConfig,
        pool_address: Address,
        initial_token_id: U256,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
    {
        // --- Gather Static Data (Context) ---
        let pool_contract = pm.get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let (token0, token1, _, _, _) = pm.get_position(initial_token_id).await?;
        let decimals0 = pm.get_decimals(token0).await?;
        let decimals1 = pm.get_decimals(token1).await?;
        let is_shitcoin = !pm.chain.stable_coins().contains(&token0);

        let context = StrategyContext {
            pm,
            app: &app,
            pool_contract,
            token0,
            token1,
            decimals0,
            decimals1,
            fee,
            tick_spacing,
            is_shitcoin,
        };

        // Fetch the fresh position data to build initial state object
        let mut state = Self::fetch_state_from_chain(&context, initial_token_id).await?;

        // --- Logging ---
        let tick_mid = (state.tick_lower + state.tick_upper) / I24::try_from(2)?;
        let tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

        let sl_disp = tick_to_price(state.stop_loss_tick, decimals0, decimals1)?;
        let rt_disp = tick_to_price(state.rebalance_trigger_tick, decimals0, decimals1)?;
        let mid_disp = tick_to_price(tick_mid_snapped, decimals0, decimals1)?;

        println!(
            "Position setup:\n  Rebalance Trigger: {}\n  Stop Loss: {}\n  Mid Price: {}\n",
            rt_disp, sl_disp, mid_disp,
        );

        loop {
            let slot0 = context.pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            let decision = Self::evaluate_decision(&state, current_tick, context.is_shitcoin);

            match decision {
                Decision::Wait => {
                    // Do nothing
                }
                Decision::TriggerStopLoss => {
                    println!(
                        "🛑 Stop loss triggered at tick {}. Closing...",
                        current_tick
                    );
                    pm.close_position(state.token_id).await?;
                    break;
                }
                Decision::TriggerRebalance => {
                    let current_price = tick_to_price(current_tick, decimals0, decimals1)?;
                    println!(
                        "♻️ Rebalance triggered at price {}. Executing swap & remint...",
                        current_price
                    );

                    // Execute the rebalance sequence
                    let new_token_id = Self::perform_rebalance(&state, &context).await?;

                    // Update state to track the NEW position
                    state = Self::fetch_state_from_chain(&context, new_token_id).await?;

                    Self::log_state(&state, &context)?;
                }
            }

            sleep(Duration::from_secs(LOOP_INTERVAL_TIME)).await;
        }

        Ok(())
    }

    /// Analyzes current tick vs triggers.
    fn evaluate_decision(state: &PositionState, current_tick: I24, is_shitcoin: bool) -> Decision {
        if should_trigger_stop_loss(is_shitcoin, current_tick, state.stop_loss_tick) {
            return Decision::TriggerStopLoss;
        }

        if should_trigger_rebalance(is_shitcoin, current_tick, state.rebalance_trigger_tick) {
            return Decision::TriggerRebalance;
        }

        Decision::Wait
    }

    /// Performs the Withdraw -> Swap -> Mint sequence.
    /// Returns the NEW Token ID.
    async fn perform_rebalance<C: Chain, P: Provider<C::Network>>(
        state: &PositionState,
        ctx: &StrategyContext<'_, C, P>,
    ) -> Result<U256> {
        let pm = ctx.pm;

        // 1. Decrease Liquidity (Withdraw everything)
        pm.decrease_liquidity(state.token_id, state.liquidity, U256::ZERO, U256::ZERO)
            .await?;

        // 2. Collect Fees + Principal
        let collect_results = pm.collect(state.token_id).await?;

        sleep(Duration::from_secs(5)).await;

        // 3. Calculate New Range
        // Set Lower to old Mid. Keep same Width.
        let tick_mid = (state.tick_lower + state.tick_upper) / I24::try_from(2)?;
        let tick_mid_snapped = snap_tick(tick_mid, ctx.tick_spacing)?;
        let tick_width = state.tick_upper - state.tick_lower;
        let tick_width_snapped = snap_tick(tick_width, ctx.tick_spacing)?;

        let new_tick_lower = tick_mid_snapped;
        let new_tick_upper = new_tick_lower + tick_width_snapped;

        // 4. Swap to re-align ratio (approx 50/50 split for the new range)
        if ctx.is_shitcoin {
            let amount_to_swap = collect_results.token1_collected / U256::from(2);
            pm.swap(ctx.token1, ctx.token0, amount_to_swap).await?;
        } else {
            let amount_to_swap = collect_results.token0_collected / U256::from(2);
            pm.swap(ctx.token0, ctx.token1, amount_to_swap).await?;
        }

        sleep(Duration::from_secs(10)).await;

        // 5. Mint New Position
        let bal0 = pm.get_token_balance(ctx.token0).await?;
        let bal1 = pm.get_token_balance(ctx.token1).await?;

        let params = MintParams {
            token0: ctx.token0,
            token1: ctx.token1,
            fee: ctx.fee,
            tickLower: new_tick_lower,
            tickUpper: new_tick_upper,
            amount0Desired: bal0,
            amount1Desired: bal1,
            amount0Min: U256::ZERO,
            amount1Min: U256::ZERO,
            recipient: ctx.app.wallet_address,
            deadline: deadline(),
        };

        // This returns a MintResult, which contains the NEW Token ID.
        let mint_result = pm.rebalance_position(params).await?;

        // Optional: Burn the old empty NFT to keep wallet clean
        // let _ = pm.burn_nft(state.token_id).await;

        Ok(mint_result.token_id)
    }

    /// Helper to build the state object from on-chain data.
    /// Calculates triggers automatically.
    async fn fetch_state_from_chain<C: Chain, P: Provider<C::Network>>(
        ctx: &StrategyContext<'_, C, P>,
        token_id: U256,
    ) -> Result<PositionState> {
        let (_, _, tick_lower, tick_upper, liquidity) = ctx.pm.get_position(token_id).await?;

        let stop_loss_tick = determine_stop_loss_tick(ctx.is_shitcoin, tick_lower, tick_upper);
        let rebalance_trigger_tick =
            determine_rebalance_tick(ctx.is_shitcoin, tick_lower, tick_upper);

        Ok(PositionState {
            token_id,
            tick_lower,
            tick_upper,
            liquidity,
            stop_loss_tick,
            rebalance_trigger_tick,
        })
    }

    fn log_state<C: Chain, P>(state: &PositionState, ctx: &StrategyContext<C, P>) -> Result<()> {
        let sl_price = tick_to_price(state.stop_loss_tick, ctx.decimals0, ctx.decimals1)?;
        let pt_price = tick_to_price(state.rebalance_trigger_tick, ctx.decimals0, ctx.decimals1)?;

        println!(
            "Updated Strategy State:\n  Token ID: {}\n  Stop Loss Price: {}\n Profit Taker Price: {}",
            state.token_id, sl_price, pt_price,
        );
        Ok(())
    }
}
