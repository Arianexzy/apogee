use crate::chains::traits::Chain;
use crate::config::app::AppConfig;
use crate::contracts::INonfungiblePositionManager::MintParams;
use crate::dex::uniswap_v3::position_manager::PositionManager;
use crate::utils::{
    helpers::*,
    tick_math::{snap_tick, tick_to_price},
};
use alloy::{
    primitives::{Address, U256, aliases::I24},
    providers::Provider,
};
use eyre::Result;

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
pub struct DynamicStrategy;

impl DynamicStrategy {
    pub async fn execute<C, P>(
        pm: &PositionManager<C, P>,
        app: AppConfig,
        pool_address: Address,
        token_id: U256,
    ) -> Result<()>
    where
        C: Chain,
        P: Provider<C::Network>,
    {
        println!("Getting pool contract and position data...");
        let pool_contract = pm.get_pool_contract(pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let (token0, token1, mut tick_lower, mut tick_upper, mut liquidity) =
            pm.get_position(token_id).await?;

        let decimals0 = pm.get_decimals(token0).await?;
        let decimals1 = pm.get_decimals(token1).await?;

        let mut tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
        let mut tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

        let mut tick_width = tick_upper - tick_lower;
        let mut tick_width_snapped = snap_tick(tick_width, tick_spacing)?;

        let is_shitcoin_token0 = !pm.chain.stable_coins().contains(&token0);

        let mut stop_loss_tick =
            determine_stop_loss_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
        println!("Position setup - Stop loss: {}", stop_loss_price);

        let mut rebalance_trigger_tick =
            determine_rebalance_tick(is_shitcoin_token0, tick_lower, tick_upper);

        let mut rebalanced = false;

        loop {
            // Update all the variables if a rebalance occurred
            if rebalanced {
                (_, _, tick_lower, tick_upper, liquidity) = pm.get_position(token_id).await?;

                tick_mid = (tick_lower + tick_upper) / I24::try_from(2)?;
                tick_mid_snapped = snap_tick(tick_mid, tick_spacing)?;

                tick_width = tick_upper - tick_lower;
                tick_width_snapped = snap_tick(tick_width, tick_spacing)?;

                rebalanced = false;
            }

            let slot0 = pool_contract.slot0().call().await?;
            let current_tick = slot0.tick;

            if should_trigger_stop_loss(is_shitcoin_token0, current_tick, stop_loss_tick) {
                println!("Stop loss triggered. Closing position...");
                pm.close_position(token_id).await?;
                break;
            }

            if should_trigger_rebalance(is_shitcoin_token0, current_tick, rebalance_trigger_tick) {
                rebalanced = true;
                println!("Rebalance triggered. Updating position...");

                // TODO: Need to add error handling in case there is no liquidity to decrease. This will most likely happen on fly.io machine restarts but I need to add in logic to handle restarts anyways
                pm.decrease_liquidity(token_id, liquidity, U256::ZERO, U256::ZERO)
                    .await?;
                let collect_results = pm.collect(token_id).await?;

                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

                tick_lower = tick_mid_snapped;
                // TODO: I need to verify that this will always result in a valid tick
                tick_upper = tick_lower + tick_width_snapped;

                let token0_amount = collect_results.token0_collected;
                let token1_amount = collect_results.token1_collected;

                // Swap half back into shitcoin
                if is_shitcoin_token0 {
                    let amount_to_swap = token1_amount / U256::from(2);
                    pm.swap(token1, token0, amount_to_swap).await?;
                } else {
                    let amount_to_swap = token0_amount / U256::from(2);
                    pm.swap(token0, token1, amount_to_swap).await?;
                }

                // I may need to wait for the swap to update on-chain but not sure
                tokio::time::sleep(tokio::time::Duration::from_secs(10)).await;

                let token0_balance = pm.get_token_balance(token0).await?;
                let token1_balance = pm.get_token_balance(token1).await?;

                let params = MintParams {
                    token0,
                    token1,
                    fee,
                    tickLower: tick_lower,
                    tickUpper: tick_upper,
                    amount0Desired: token0_balance,
                    amount1Desired: token1_balance,
                    amount0Min: U256::ZERO,
                    amount1Min: U256::ZERO,
                    recipient: app.wallet_address,
                    deadline: deadline(),
                };

                pm.rebalance_position(params).await?;

                rebalance_trigger_tick = tick_upper;
                stop_loss_tick = tick_lower;

                let stop_loss_price = tick_to_price(stop_loss_tick, decimals0, decimals1)?;
                println!("New Stop loss: {}", stop_loss_price);
            }

            // Sleep for X minutes
            // TODO: Change this to be longer, maybe 5 mins, when going to production
            tokio::time::sleep(tokio::time::Duration::from_secs(120)).await;
        }

        Ok(())
    }
}
