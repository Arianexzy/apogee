use crate::api::okx::aggregator::Aggregator;
use crate::config::app::AppConfig;
use crate::config::chains::base::BaseNetwork;
use crate::contracts::INonfungiblePositionManager::MintParams;
use crate::contracts::INonfungiblePositionManager::{Collect, DecreaseLiquidity};
use crate::contracts::{IERC20, INonfungiblePositionManager, IUniswapV3Pool};
use crate::dex::base::addresses::{self, ETH_ADDRESS, STABLE_COINS, USDC_ADDRESS};
use crate::utils::helpers::deadline;
use crate::utils::tick_math::price_to_tick;
use alloy::primitives::aliases::I24;
use alloy::primitives::{Address, B256, U256, utils::parse_units};
use alloy::providers::Provider;
use eyre::{Result, bail, eyre};
use op_alloy_network::Optimism;
use std::sync::Arc;

type NfpmInstance<P> =
    INonfungiblePositionManager::INonfungiblePositionManagerInstance<Arc<P>, Optimism>;

#[derive(Debug)]
#[allow(dead_code)]
pub struct DecreaseLiquidityResult {
    pub tx_hash: String,
    pub amount0: U256,
    pub amount1: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct CollectFeesResult {
    pub tx_hash: String,
    pub token0_collected: U256,
    pub token1_collected: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug)]
pub struct OpenPositionParams {
    pub token0: Address,
    pub token1: Address,
    pub pool_address: Address,
    pub price_lower: f64,
    pub price_upper: f64,
    pub amount0_desired: String,
    pub amount1_desired: String,
    pub amount0_min: U256,
    pub amount1_min: U256,
}

#[derive(Clone)]
pub struct PositionManager<P> {
    app: AppConfig,
    pub nfpm: NfpmInstance<P>,
    pub provider: Arc<P>,
}

impl<P: Provider<Optimism>> PositionManager<P> {
    pub fn new(provider: Arc<P>, app: AppConfig) -> Self {
        let nfpm = INonfungiblePositionManager::new(
            addresses::NONFUNGIBLE_POSITION_MANAGER,
            Arc::clone(&provider),
        );
        Self {
            app,
            nfpm,
            provider,
        }
    }

    pub async fn get_pool_contract(
        &self,
        pool_address: Address,
    ) -> Result<IUniswapV3Pool::IUniswapV3PoolInstance<impl Provider<Optimism>, Optimism>> {
        Ok(IUniswapV3Pool::new(pool_address, &self.provider))
    }

    pub async fn get_position(&self, token_id: U256) -> Result<(Address, Address, I24, I24)> {
        let position = self.nfpm.positions(token_id).call().await?;
        Ok((
            position.token0,
            position.token1,
            position.tickLower,
            position.tickUpper,
        ))
    }

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;

        let slot0 = pool_contract.slot0().call().await?;
        let fee = pool_contract.fee().call().await?;
        let liquidity = pool_contract.liquidity().call().await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        println!("Current tick: {}", slot0.tick);
        println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
        println!("Current Fee Tier: {}", fee);
        println!("Current Liquidity: {}", liquidity);
        println!("Current Tick Spacing: {}", tick_spacing);

        Ok(())
    }

    pub async fn open_position(&self, params: OpenPositionParams) -> Result<()> {
        let wallet = self.app.wallet_address;
        let deadline = deadline();
        let decimals_token0 = self.get_decimals(params.token0).await?;
        let decimals_token1 = self.get_decimals(params.token1).await?;

        let raw_amount0_desired =
            parse_units(params.amount0_desired.as_str(), decimals_token0)?.into();
        let raw_amount1_desired =
            parse_units(params.amount1_desired.as_str(), decimals_token1)?.into();

        let pool_contract = self.get_pool_contract(params.pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let tick_lower = price_to_tick(
            params.price_lower,
            decimals_token0,
            decimals_token1,
            tick_spacing,
        )?;
        let tick_upper = price_to_tick(
            params.price_upper,
            decimals_token0,
            decimals_token1,
            tick_spacing,
        )?;

        if tick_lower >= tick_upper {
            bail!("Invalid range: tick_lower must be < tick_upper");
        }
        let params = MintParams {
            token0: params.token0,
            token1: params.token1,
            fee,
            tickLower: tick_lower,
            tickUpper: tick_upper,
            amount0Desired: raw_amount0_desired,
            amount1Desired: raw_amount1_desired,
            amount0Min: params.amount0_min,
            amount1Min: params.amount1_min,
            recipient: wallet,
            deadline: deadline,
        };

        println!("Opening position with params:");
        println!("  Token0: {}", params.token0);
        println!("  Token1: {}", params.token1);
        println!("  Fee: {}", fee);
        println!("  Tick Range: {} to {}", tick_lower, tick_upper);
        println!("  Amount0 Desired: {}", raw_amount0_desired);
        println!("  Amount1 Desired: {}", raw_amount1_desired);
        println!("  Recipient: {}", wallet);

        let approve_token0_tx = self
            .approve_transfer_to_nfpm(params.token0, params.amount0Desired)
            .await?;
        println!("Approve Token0 Tx Hash: {}", approve_token0_tx);

        let approve_token1_tx = self
            .approve_transfer_to_nfpm(params.token1, params.amount1Desired)
            .await?;
        println!("Approve Token1 Tx Hash: {}", approve_token1_tx);

        let tx = self.nfpm.mint(params).send().await?.get_receipt().await?;

        // TODO: Decode logs from tx to get the return values from mint()
        // TODO: Refund any remaining token values that were not added to the LP

        println!(
            "Position opened successfully: {:?}",
            tx.inner.transaction_hash
        );

        Ok(())
    }

    async fn approve_transfer_to_nfpm(&self, token: Address, value: U256) -> Result<B256> {
        let token_contract = IERC20::new(token, &self.provider);

        // Send approval transaction
        let pending_tx = token_contract
            .approve(addresses::NONFUNGIBLE_POSITION_MANAGER, value)
            .send()
            .await?;
        let receipt = pending_tx.get_receipt().await?;

        if !receipt.inner.inner.status() {
            return Err(eyre!("Approval transaction failed"));
        }

        Ok(receipt.inner.transaction_hash)
    }

    //** REMEMBER!! -->>> OKX doesn't work in the Philippines so need the VPN.
    pub async fn close_position(&self, token_id: U256) -> Result<()> {
        let positions = self.nfpm.positions(token_id).call().await?;

        let decrease_result = self
            .decrease_liquidity(token_id, positions.liquidity, U256::ZERO, U256::ZERO)
            .await?;
        if !decrease_result.success {
            return Err(eyre!(
                "Failed to decrease liquidity: {}",
                decrease_result.tx_hash
            ));
        }

        let collect_result = self.collect(token_id).await?;
        if !collect_result.success {
            return Err(eyre!("Failed to collect fees: {}", collect_result.tx_hash));
        }

        let shitcoin = self.determine_shitcoin(positions.token0, positions.token1);
        println!("Trading away shitcoin: {}", shitcoin);
        self.execute_swap(shitcoin).await?;

        println!("Burning NFT...");
        self.burn_nft(token_id).await?;

        println!(
            "Position for token ID {} has been successfully closed, liquidated, and burned.",
            token_id
        );
        Ok(())
    }

    pub async fn decrease_liquidity(
        &self,
        token_id: U256,
        liquidity: u128,
        amount0_min: U256,
        amount1_min: U256,
    ) -> Result<DecreaseLiquidityResult> {
        if liquidity == 0 {
            println!("No liquidity to withdraw");
            return Ok(DecreaseLiquidityResult {
                tx_hash: "".to_string(),
                amount0: U256::ZERO,
                amount1: U256::ZERO,
                gas_used: 0,
                success: true,
            });
        }

        let deadline = U256::from(chrono::Utc::now().timestamp() + 60); // 1min deadline
        let decrease_params = INonfungiblePositionManager::DecreaseLiquidityParams {
            tokenId: token_id,
            liquidity,
            amount0Min: amount0_min,
            amount1Min: amount1_min,
            deadline,
        };

        let pending_tx = self.nfpm.decreaseLiquidity(decrease_params).send().await?;
        let receipt = pending_tx.get_receipt().await?;

        let success = receipt.inner.inner.status();
        let tx_hash = format!("{:?}", receipt.inner.transaction_hash);
        let gas_used = receipt.inner.gas_used;

        let maybe_log = receipt.inner.decoded_log::<DecreaseLiquidity>();
        let Some(decrease_liquidity_log) = maybe_log else {
            bail!("Decrease Liquidity log not emitted!")
        };
        let amount0 = decrease_liquidity_log.data.amount0;
        let amount1 = decrease_liquidity_log.data.amount1;

        println!(
            "Decrease liquidity - TX: {}, Amount0: {}, Amount1: {}, Gas: {}, Success: {}",
            tx_hash, amount0, amount1, gas_used, success
        );

        Ok(DecreaseLiquidityResult {
            tx_hash,
            amount0,
            amount1,
            gas_used,
            success: true,
        })
    }

    pub async fn collect(&self, token_id: U256) -> Result<CollectFeesResult> {
        let collect_params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.app.wallet_address,
            amount0Max: u128::MAX.into(),
            amount1Max: u128::MAX.into(),
        };

        let pending_tx = self.nfpm.collect(collect_params).send().await?;
        let receipt = pending_tx.get_receipt().await?;

        let success = receipt.inner.inner.status();
        let tx_hash = format!("{:?}", receipt.inner.transaction_hash);
        let gas_used = receipt.inner.gas_used;

        let maybe_log = receipt.inner.decoded_log::<Collect>();
        let Some(collect_log) = maybe_log else {
            bail!("Collect Fees log not emitted!")
        };
        let token0_collected = collect_log.data.amount0;
        let token1_collected = collect_log.data.amount1;

        println!(
            "Collect fees - TX: {}, Token0: {}, Token1: {}, Gas: {}, Success: {}",
            tx_hash, token0_collected, token1_collected, gas_used, success
        );

        Ok(CollectFeesResult {
            tx_hash,
            token0_collected,
            token1_collected,
            gas_used,
            success,
        })
    }

    //** REMEMBER!! -->>> OKX doesn't work in the Philippines so need the VPN.
    pub async fn execute_swap(&self, from_token: Address) -> Result<()> {
        let token_balance = self.get_token_balance(from_token).await?;
        if token_balance == U256::ZERO {
            println!("Token balance is zero. No swap needed.");
            return Ok(());
        }

        let network = BaseNetwork::from_env();
        let okx_aggregator = Aggregator::new(
            network.http_rpc_url.to_string(),
            network.chain_id.to_string(),
        )?;

        let native_token_address = ETH_ADDRESS;
        let to_token = USDC_ADDRESS;
        let slippage = "0.005".to_string();

        okx_aggregator
            .execute_swap(
                native_token_address,
                from_token,
                to_token,
                token_balance,
                slippage,
            )
            .await?;

        Ok(())
    }

    async fn get_token_balance(&self, token: Address) -> Result<U256> {
        let token_contract: IERC20::IERC20Instance<_, Optimism> =
            IERC20::new(token, &self.provider);
        Ok(token_contract
            .balanceOf(self.app.wallet_address)
            .call()
            .await?)
    }

    pub async fn burn_nft(&self, token_id: U256) -> Result<bool> {
        const MAX_RETRIES: u32 = 3;
        const RETRY_DELAY_SECONDS: u64 = 2;

        // Blockchain needs time to update balances, so we need to check it first
        // as Uniswap burn function will revert if all three of these balances below are not zero
        for attempt in 1..=MAX_RETRIES {
            let position = self.nfpm.positions(token_id).call().await?;

            if position.liquidity > 0 || position.tokensOwed0 > 0 || position.tokensOwed1 > 0 {
                println!(
                    "Attempt {}: Position not ready for burn - Liquidity: {}, TokensOwed0: {}, TokensOwed1: {}",
                    attempt, position.liquidity, position.tokensOwed0, position.tokensOwed1
                );

                if attempt < MAX_RETRIES {
                    println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                    tokio::time::sleep(tokio::time::Duration::from_secs(RETRY_DELAY_SECONDS)).await;
                    continue;
                } else {
                    return Err(eyre!(
                        "Position still not cleared after {} attempts - Liquidity: {}, TokensOwed0: {}, TokensOwed1: {}",
                        MAX_RETRIES,
                        position.liquidity,
                        position.tokensOwed0,
                        position.tokensOwed1
                    ));
                }
            }

            match self.nfpm.burn(token_id).send().await {
                Ok(pending_tx) => {
                    let receipt = pending_tx.get_receipt().await?;
                    let success = receipt.inner.inner.status();

                    match success {
                        true => {
                            println!(
                                "NFT Position {} burned successfully on attempt {}. TX: {}",
                                token_id, attempt, receipt.inner.transaction_hash
                            );
                            return Ok(true);
                        }
                        false => {
                            println!(
                                "Attempt {}: Failed to burn NFT Position {}. TX: {}",
                                attempt, token_id, receipt.inner.transaction_hash
                            );

                            if attempt < MAX_RETRIES {
                                println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                                tokio::time::sleep(tokio::time::Duration::from_secs(
                                    RETRY_DELAY_SECONDS,
                                ))
                                .await;
                            }
                        }
                    }
                }
                Err(e) => {
                    println!(
                        "Attempt {}: Burn transaction failed with error: {}",
                        attempt, e
                    );

                    if attempt < MAX_RETRIES {
                        println!("Waiting {} seconds before retry...", RETRY_DELAY_SECONDS);
                        tokio::time::sleep(tokio::time::Duration::from_secs(RETRY_DELAY_SECONDS))
                            .await;
                    } else {
                        return Err(e.into());
                    }
                }
            }
        }

        Err(eyre!("Failed to burn NFT after {} attempts", MAX_RETRIES))
    }

    pub fn determine_shitcoin(&self, token0: Address, token1: Address) -> Address {
        if STABLE_COINS.contains(&token0) {
            token1
        } else {
            token0
        }
    }

    pub fn determine_stop_loss_tick(
        &self,
        is_shitcoin_token0: bool,
        tick_lower: I24,
        tick_upper: I24,
    ) -> I24 {
        if is_shitcoin_token0 {
            tick_lower
        } else {
            tick_upper
        }
    }

    pub fn determine_rebalance_tick(
        &self,
        is_shitcoin_token0: bool,
        tick_lower: I24,
        tick_upper: I24,
    ) -> I24 {
        if is_shitcoin_token0 {
            tick_upper
        } else {
            tick_lower
        }
    }

    pub fn should_trigger_stop_loss(
        &self,
        is_shitcoin_token0: bool,
        current_tick: I24,
        stop_loss_tick: I24,
    ) -> bool {
        if is_shitcoin_token0 {
            current_tick <= stop_loss_tick
        } else {
            current_tick >= stop_loss_tick
        }
    }

    pub fn should_trigger_rebalance(
        &self,
        is_shitcoin_token0: bool,
        current_tick: I24,
        rebalance_tick: I24,
    ) -> bool {
        if is_shitcoin_token0 {
            current_tick >= rebalance_tick
        } else {
            current_tick <= rebalance_tick
        }
    }

    pub fn update_trailing_stop_loss(
        &self,
        is_shitcoin_token0: bool,
        current_tick: I24,
        stop_loss: &mut I24,
        tick_lower: I24,
        tick_upper: I24,
        tick_mid: I24,
    ) {
        if is_shitcoin_token0 {
            // Move stop loss up
            if current_tick >= tick_upper && tick_mid > *stop_loss {
                *stop_loss = tick_mid;
                println!("Updated stop loss to: {stop_loss}");
            }
        } else {
            // Move stop loss down
            if current_tick <= tick_lower && tick_mid < *stop_loss {
                *stop_loss = tick_mid;
                println!("Updated stop loss to: {stop_loss}");
            }
        }
    }

    pub async fn get_decimals(&self, token: Address) -> Result<u8> {
        let token_contract = IERC20::new(token, &self.provider);
        Ok(token_contract.decimals().call().await?)
    }
}
